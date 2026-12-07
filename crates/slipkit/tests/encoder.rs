//! Tests for the encoder, its options and the report it returns.
//!
//! Reference bytes come from core lowering and encoding, and reference
//! previews from decoding those bytes and drawing them, so the encoder is
//! checked against the pipeline rather than against the free functions.

#![cfg(all(
    feature = "raster",
    feature = "preview",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

use slipkit::{Document, Encoder, Error, Output, Painter, Profile, RenderMode, Report, profile};

mod common;

/// A 100x50 PNG.
const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAANUlEQVR42u3WsQ0AMAgEsd9/abIANSLIt4DbSw0UCASyDkkTBAKBQCCQ/xFLBIFAIBDIIeQBbG/nCBAJGWAAAAAASUVORK5CYII=";

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

fn expected_bytes(
    document: &Document,
    profile: &Profile,
    options: &slipkit::Options,
    painter: &Painter,
) -> Vec<u8> {
    let lowered = slipkit_core::lower(
        document,
        profile,
        options,
        Some(&slipkit_render::Rasterizer::new(painter)),
    )
    .unwrap();
    slipkit_core::protocol::encode(&lowered.ops, profile).unwrap()
}

fn expected_preview(
    document: &Document,
    profile: &Profile,
    options: &slipkit::Options,
    painter: &Painter,
) -> Vec<u8> {
    let bytes = expected_bytes(document, profile, options, painter);
    let ops = slipkit_core::protocol::escpos::decode(&bytes, profile);
    slipkit_render::render_png_with(painter, &ops, profile).unwrap()
}

#[test]
fn encoder_bytes_match_core_lowering() {
    let painter = Painter::new().unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let profile = profile::by_id("TM-T88V").unwrap();
    let expected = expected_bytes(&document, &profile, &slipkit::Options::default(), &painter);
    let output: Output = Encoder::new(&profile).encode(&document).unwrap();
    assert_eq!(output.bytes, expected);
    assert_eq!(output.report, Report::default());
}

#[test]
fn encoder_reports_a_raster_band() {
    let json = format!(r#"{{"schema":1,"root":{{"type":"image","data":"{LOGO}"}}}}"#);
    let document = document(&json);
    let profile = profile::by_id("TM-T88V").unwrap();
    let output = Encoder::new(&profile).encode(&document).unwrap();
    assert_eq!(output.report.raster_bands.len(), 1);
    assert_eq!(output.report.raster_bands[0].nodes, ["root"]);
}

#[test]
fn native_mode_fails_with_the_node_path() {
    let json = format!(r#"{{"schema":1,"root":{{"type":"image","data":"{LOGO}"}}}}"#);
    let document = document(&json);
    let profile = profile::by_id("TM-T88V").unwrap();
    let error = Encoder::new(&profile)
        .mode(RenderMode::Native)
        .encode(&document)
        .unwrap_err();
    assert_eq!(error.path(), Some("root"));
}

#[test]
fn preview_follows_the_render_mode() {
    let painter = Painter::new().unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let profile = profile::by_id("TM-T88V").unwrap();
    for mode in [RenderMode::Auto, RenderMode::Raster, RenderMode::Native] {
        let options = slipkit::Options::default().mode(mode);
        let png = Encoder::new(&profile)
            .mode(mode)
            .preview(&document)
            .unwrap();
        assert_eq!(
            png,
            expected_preview(&document, &profile, &options, &painter),
            "{mode:?}"
        );
    }
}

#[test]
fn a_caller_painter_is_used_for_both_steps() {
    let painter = Painter::new().unwrap();
    let json = format!(r#"{{"schema":1,"root":{{"type":"image","data":"{LOGO}"}}}}"#);
    let document = document(&json);
    let profile = profile::by_id("TM-T88V").unwrap();
    let options = slipkit::Options::default();
    let output = Encoder::new(&profile)
        .painter(&painter)
        .encode(&document)
        .unwrap();
    assert_eq!(
        output.bytes,
        expected_bytes(&document, &profile, &options, &painter)
    );
    let png = Encoder::new(&profile)
        .painter(&painter)
        .preview(&document)
        .unwrap();
    assert_eq!(
        png,
        expected_preview(&document, &profile, &options, &painter)
    );
}

#[test]
fn native_mode_with_a_painter_names_every_fallback_culprit() {
    let document = |json: &str| Document::from_json(json).unwrap();
    let profile = profile::by_id("TM-T88V").unwrap();
    let painter = Painter::new().unwrap();
    for json in [
        r#"{"schema":1,"root":{"type":"image","data":"AAAA"}}"#,
        r#"{"schema":1,"root":{"type":"text","content":"مرحبا"}}"#,
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"qr","data":"hi"},{"type":"barcode","kind":"code128","data":"ABC"}]}}"#,
    ] {
        let expected = slipkit_core::lower(
            &document(json),
            &profile,
            &slipkit::Options::default().mode(RenderMode::Native),
            Some(&slipkit_render::Rasterizer::new(&painter)),
        )
        .unwrap_err();
        let with_painter = Encoder::new(&profile)
            .painter(&painter)
            .mode(RenderMode::Native)
            .encode(&document(json))
            .unwrap_err();
        assert_eq!(with_painter.path(), expected.path(), "{json}");
        assert!(with_painter.path().is_some(), "{json}");
    }
}

#[test]
fn a_star_preview_is_unsupported_without_a_path() {
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let profile = profile::by_id("TSP100IV").unwrap();
    let error = Encoder::new(&profile).preview(&document).unwrap_err();
    assert_eq!(error.path(), None);
    assert_eq!(
        error.to_string(),
        "unsupported: preview needs an ESC/POS profile"
    );
}

#[test]
fn options_select_the_mode_like_the_mode_setter() {
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let profile = profile::by_id("TM-T88V").unwrap();
    let options = slipkit::Options::default().mode(RenderMode::Raster);
    let with_options = Encoder::new(&profile)
        .options(options)
        .encode(&document)
        .unwrap();
    let with_mode = Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap();
    assert_eq!(with_options.bytes, with_mode.bytes);
    assert_eq!(with_options.report, with_mode.report);
    assert_eq!(with_options.report.raster_bands.len(), 1);
}

#[test]
fn a_caller_painter_decides_what_prints() {
    let painter = Painter::with_font_data(common::naskh_data()).expect("the Naskh subset parses");
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"مرحبا"}}"#);
    let profile = profile::by_id("TM-T88V").unwrap();
    let output = Encoder::new(&profile)
        .painter(&painter)
        .encode(&document)
        .unwrap();
    assert_eq!(output.report.raster_bands.len(), 1);
    let error = Encoder::new(&profile).encode(&document).unwrap_err();
    assert!(
        matches!(error, Error::Invalid { .. }),
        "the bundled font has no Arabic glyph: {error:?}"
    );
}

#[test]
fn a_page_too_tall_is_a_render_error() {
    let feeds = [r#"{"type":"feed","lines":255}"#; 300].join(",");
    let document = document(&format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[{feeds}]}}}}"#
    ));
    let profile = profile::by_id("TM-T88V").unwrap();
    let error = Encoder::new(&profile).preview(&document).unwrap_err();
    assert_eq!(error.path(), None);
    assert_eq!(
        error.to_string(),
        "cannot render: the page is taller than 65535 dots"
    );
}

#[test]
fn a_raster_preview_differs_from_the_auto_preview() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"abcdefghijklmnopqrstuvwxyz0123","style":{"width":300}},
            {"type":"feed","lines":1}]}}"#,
    );
    let profile = profile::by_id("TM-P80").unwrap();
    let auto = Encoder::new(&profile).preview(&document).unwrap();
    let raster = Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .preview(&document)
        .unwrap();
    assert_ne!(
        auto, raster,
        "Auto uses 13-dot cells, Raster uses 12-dot cells"
    );
}

#[test]
fn a_caller_painter_draws_the_preview() {
    let data = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../slipkit-render/testdata/IBMPlexMono-Regular.ttf"
    ))
    .expect("the Plex face is checked in");
    let painter = Painter::with_font_data(data).expect("the Plex face parses");
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi"},{"type":"feed","lines":1}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    let options = slipkit::Options::default();
    let png = Encoder::new(&profile)
        .painter(&painter)
        .preview(&document)
        .unwrap();
    assert_eq!(
        png,
        expected_preview(&document, &profile, &options, &painter)
    );
    assert_ne!(png, Encoder::new(&profile).preview(&document).unwrap());
}
