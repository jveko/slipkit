//! Every error kind the C surface reports, with its path.

mod common;

use serde_json::Value;

/// Returns the error kind of a parsed error body.
fn error_kind(error: &Value) -> &str {
    error["kind"].as_str().expect("the error carries a kind")
}

/// Returns a minimal profile whose printable width is zero.
const ZERO_WIDTH_PROFILE: &str = r#"{"id":"x","name":"X","vendor":"X","protocol":"escpos",
"media":{"kind":"roll","dpi":203,"width_dots":0},"fonts":[],"code_pages":[],
"caps":{"barcode_a":false,"barcode_b":false,"bit_image_column":false,
"bit_image_raster":true,"graphics":false,"high_density":false,"qr":false,
"pdf417":false,"cut_full":false,"cut_partial":false,"pulse_standard":false,
"pulse_bel":false,"star_commands":false}}"#;

/// Builds a document whose feed lines exceed the height of a page bitmap.
fn too_tall_document() -> String {
    let feed = r#"{"type":"feed","lines":255}"#;
    let children = [feed; 9].join(",");
    format!(r#"{{"schema":1,"root":{{"type":"column","children":[{children}]}}}}"#)
}

#[test]
fn invalid_json_for_a_document() {
    let error = common::preview("{", "TM-T88V", None).expect_err("the document is not JSON");
    assert_eq!(error_kind(&error), "invalid_json");
    assert!(error.get("path").is_none(), "invalid JSON names no path");
    assert!(
        error.get("printed").is_none(),
        "a preview error carries no printed field"
    );
}

#[test]
fn invalid_json_for_a_profile() {
    let error = common::preview(common::fixture(), "{", None).expect_err("the profile is not JSON");
    assert_eq!(error_kind(&error), "invalid_json");
    assert!(error.get("path").is_none(), "invalid JSON names no path");
}

#[test]
fn invalid_json_for_options() {
    let error = common::preview(common::fixture(), "TM-T88V", Some(r#"{"mode":"nope"}"#))
        .expect_err("the options are not a known mode");
    assert_eq!(error_kind(&error), "invalid_json");
    assert!(error.get("path").is_none(), "invalid JSON names no path");
}

#[test]
fn schema_is_reported() {
    let document = r#"{"schema":2,"root":{"type":"text","content":"x"}}"#;
    let error = common::preview(document, "TM-T88V", None).expect_err("the schema is unsupported");
    assert_eq!(error_kind(&error), "schema");
    assert!(error.get("path").is_none(), "a schema error names no path");
}

#[test]
fn an_invalid_document_value_names_the_path() {
    let document = r#"{"schema":1,"root":{"type":"drawer","pin":3}}"#;
    let error = common::preview(document, "TM-T88V", None).expect_err("the pin is invalid");
    assert_eq!(error_kind(&error), "invalid_value");
    assert_eq!(error["path"], "root.pin");
}

#[test]
fn an_invalid_profile_value_names_its_path() {
    let error = common::preview(common::fixture(), ZERO_WIDTH_PROFILE, None)
        .expect_err("the width is invalid");
    assert_eq!(error_kind(&error), "invalid_value");
    assert_eq!(error["path"], "media.width_dots");
}

#[test]
fn an_invalid_option_value_names_its_path() {
    let document = r#"{"schema":1,"root":{"type":"drawer","pin":2}}"#;
    let error = common::preview(document, "TM-T88V", Some(r#"{"drawer_on_ms":101}"#))
        .expect_err("the pulse time is invalid");
    assert_eq!(error_kind(&error), "invalid_value");
    assert_eq!(error["path"], "options.drawer_on_ms");
}

#[test]
fn the_document_is_checked_before_the_profile() {
    let document = br#"{"schema":2,"root":{"type":"text","content":"x"}}"#;
    let error = common::preview_raw(document, &[0xFF], None)
        .expect_err("the schema is unsupported and the profile is not UTF-8");
    assert_eq!(error_kind(&error), "schema");
}

#[test]
fn invalid_utf8_profile_is_invalid_input() {
    let error = common::preview_raw(common::fixture().as_bytes(), &[0xFF], None)
        .expect_err("the profile is not UTF-8");
    assert_eq!(error_kind(&error), "invalid_input");
}

#[test]
fn an_unsupported_band_names_the_node() {
    let error = common::preview(
        common::fixture(),
        "generic-80mm",
        Some(r#"{"mode":"native"}"#),
    )
    .expect_err("the image needs drawing");
    assert_eq!(error_kind(&error), "unsupported");
    assert_eq!(error["path"], "root.children[3]");
}

#[test]
fn a_preview_that_cannot_be_drawn_is_render() {
    let error =
        common::preview(&too_tall_document(), "TM-T88V", None).expect_err("the page is too tall");
    assert_eq!(error_kind(&error), "render");
    assert!(error.get("path").is_none(), "a render error names no path");
}

#[test]
fn an_unknown_profile_is_reported() {
    let error =
        common::preview(common::fixture(), "NoSuch", None).expect_err("the profile is unknown");
    assert_eq!(error_kind(&error), "unknown_profile");
}

#[test]
fn an_ambiguous_profile_is_reported() {
    let error =
        common::preview(common::fixture(), "RP-F10", None).expect_err("the profile is ambiguous");
    assert_eq!(error_kind(&error), "ambiguous_profile");
}

#[test]
fn invalid_utf8_is_invalid_input() {
    let error =
        common::preview_bytes(&[0xFF], "TM-T88V", None).expect_err("the document is not UTF-8");
    assert_eq!(error_kind(&error), "invalid_input");
}

#[test]
fn a_null_document_with_a_length_is_invalid_input() {
    let error = common::preview_null_document(2, "TM-T88V")
        .expect_err("a null pointer with a length is invalid input");
    assert_eq!(error_kind(&error), "invalid_input");
}

#[test]
fn a_null_document_without_a_length_is_the_empty_string() {
    let error = common::preview_null_document(0, "TM-T88V")
        .expect_err("the empty string is not a document");
    assert_eq!(error_kind(&error), "invalid_json");
}

#[test]
fn null_options_with_a_length_are_invalid_input() {
    let error = common::preview_null_options(3)
        .expect_err("a null options pointer with a length is invalid input");
    assert_eq!(error_kind(&error), "invalid_input");
}

#[test]
fn a_length_above_the_pointer_limit_is_invalid_input() {
    let error =
        common::preview_length_too_long().expect_err("a length above isize::MAX is invalid input");
    assert_eq!(error_kind(&error), "invalid_input");
}

#[test]
fn a_render_error_names_its_node() {
    let content = "x\n".repeat(3000);
    let document = serde_json::json!({
        "schema": 1,
        "root": { "type": "text", "content": content },
    })
    .to_string();
    let error = common::preview(&document, "TM-T88V", Some(r#"{"mode":"raster"}"#))
        .expect_err("the band is taller than a bitmap can hold");
    assert_eq!(error_kind(&error), "render");
    assert_eq!(error["path"], "root");
}

/// Checks that one error body is `kind` and carries no `printed` field.
fn assert_no_printed(kind: &str, error: &Value) {
    assert_eq!(error_kind(error), kind);
    assert!(
        error.get("printed").is_none(),
        "{kind}: an error outside a print carries no printed field"
    );
}

#[test]
fn no_error_from_preview_or_encode_carries_printed() {
    // Profiles is absent on purpose: no caller input can fail it, and its only
    // error is the internal body a broken bundle or a caught panic produces,
    // which a test cannot reach. `contract.rs` covers its success shape.
    let too_tall = too_tall_document();
    let tall_text = serde_json::json!({
        "schema": 1,
        "root": { "type": "text", "content": "x\n".repeat(3000) },
    })
    .to_string();
    let schema = r#"{"schema":2,"root":{"type":"text","content":"x"}}"#;
    let invalid = r#"{"schema":1,"root":{"type":"drawer","pin":3}}"#;
    let native = Some(r#"{"mode":"native"}"#);
    let raster = Some(r#"{"mode":"raster"}"#);
    let cases = [
        ("invalid_json", common::preview("{", "TM-T88V", None)),
        ("schema", common::preview(schema, "TM-T88V", None)),
        ("invalid_value", common::preview(invalid, "TM-T88V", None)),
        ("render", common::preview(&too_tall, "TM-T88V", None)),
        (
            "unsupported",
            common::preview(common::fixture(), "generic-80mm", native),
        ),
        (
            "unknown_profile",
            common::preview(common::fixture(), "NoSuch", None),
        ),
        (
            "ambiguous_profile",
            common::preview(common::fixture(), "RP-F10", None),
        ),
        (
            "invalid_input",
            common::preview_bytes(&[0xFF], "TM-T88V", None),
        ),
        (
            "invalid_json",
            common::encode("{", "TM-T88V", None).map(|(bytes, _)| bytes),
        ),
        (
            "schema",
            common::encode(schema, "TM-T88V", None).map(|(bytes, _)| bytes),
        ),
        (
            "invalid_value",
            common::encode(invalid, "TM-T88V", None).map(|(bytes, _)| bytes),
        ),
        (
            "render",
            common::encode(&tall_text, "TM-T88V", raster).map(|(bytes, _)| bytes),
        ),
        (
            "unsupported",
            common::encode(common::fixture(), "generic-80mm", native).map(|(bytes, _)| bytes),
        ),
        (
            "unknown_profile",
            common::encode(common::fixture(), "NoSuch", None).map(|(bytes, _)| bytes),
        ),
        (
            "ambiguous_profile",
            common::encode(common::fixture(), "RP-F10", None).map(|(bytes, _)| bytes),
        ),
    ];
    for (kind, result) in cases {
        let error = result.expect_err("the call fails");
        assert_no_printed(kind, &error);
    }
}

#[test]
fn the_profile_is_checked_before_the_options() {
    let error = common::preview(common::fixture(), "NoSuch", Some("{"))
        .expect_err("the profile is unknown and the options are not JSON");
    assert_eq!(error_kind(&error), "unknown_profile");
}

#[test]
fn the_profile_is_checked_before_the_options_in_a_print() {
    let error = common::print_tcp("127.0.0.1:abc", common::fixture(), "NoSuch", Some("{"))
        .expect_err("the profile is unknown and the options are not JSON");
    assert_eq!(error_kind(&error), "unknown_profile");
    assert_eq!(error["printed"], "nothing");
}
