//! The C surface agreed with the facade: outputs, options and the result rules.

mod common;

use slipkit::{Document, Encoder, Options, RenderMode, profile};

#[test]
fn the_abi_version_is_one() {
    assert_eq!(slipkit_ffi::slipkit_abi_version(), 1);
}

#[test]
fn preview_matches_the_facade_for_three_profiles() {
    let document = Document::from_json(common::fixture()).expect("the fixture parses");
    for name in ["TM-T88V", "TSP100IV", "generic-80mm"] {
        let profile = profile::find(name).expect("the profile resolves");
        let expected = Encoder::new(&profile)
            .preview(&document)
            .expect("the facade draws the fixture");
        let actual = common::preview(common::fixture(), name, None).expect("the preview succeeds");
        assert_eq!(actual, expected, "{name}");
    }
}

#[test]
fn encode_matches_the_facade_for_three_profiles() {
    let document = Document::from_json(common::fixture()).expect("the fixture parses");
    for name in ["TM-T88V", "TSP100IV", "generic-80mm"] {
        let profile = profile::find(name).expect("the profile resolves");
        let output = Encoder::new(&profile)
            .encode(&document)
            .expect("the facade encodes the fixture");
        let (bytes, report) =
            common::encode(common::fixture(), name, None).expect("the encode succeeds");
        assert_eq!(bytes, output.bytes, "{name}");
        assert_eq!(
            report,
            serde_json::to_vec(&output.report).expect("the report serializes"),
            "{name}"
        );
    }
}

#[test]
fn raster_options_match_the_facade_for_encode() {
    let document = Document::from_json(common::fixture()).expect("the fixture parses");
    let profile = profile::by_id("TM-T88V").expect("the profile exists");
    let output = Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .encode(&document)
        .expect("the facade encodes the fixture");
    let (bytes, report) =
        common::encode(common::fixture(), "TM-T88V", Some(r#"{"mode":"raster"}"#))
            .expect("the encode succeeds");
    assert_eq!(bytes, output.bytes);
    assert_eq!(
        report,
        serde_json::to_vec(&output.report).expect("the report serializes")
    );
}

#[test]
fn the_document_is_checked_before_the_profile_for_encode() {
    let schema_2 = r#"{"schema":2,"root":{"type":"text","content":"x"}}"#;
    let error = common::encode(schema_2, "{", None).expect_err("the encode fails");
    assert_eq!(error["kind"], "schema");
}

#[test]
fn profiles_lists_the_bundled_set() {
    let json = common::profiles().expect("profiles succeeds");
    let entries: Vec<serde_json::Value> =
        serde_json::from_slice(&json).expect("profiles returns a JSON array");
    let expected = profile::builtin().expect("the bundled profiles parse");
    assert_eq!(entries.len(), expected.len());
    assert_eq!(entries[0]["id"], "generic-80mm");
    for entry in &entries {
        let object = entry.as_object().expect("an entry is an object");
        let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            ["aliases", "id", "name", "protocol", "vendor"],
            "entry {}",
            entry["id"]
        );
    }
    let index = |id: &str| {
        entries
            .iter()
            .position(|entry| entry["id"] == id)
            .expect("the profile is listed")
    };
    let tm = &entries[index("TM-T88V")];
    assert_eq!(tm["vendor"], "Epson");
    assert_eq!(tm["protocol"], "escpos");
    assert_eq!(tm["aliases"], serde_json::json!(["TM-T88VI", "TM-T88VII"]));
    let tsp = &entries[index("TSP100IV")];
    assert_eq!(tsp["vendor"], "Star Micronics");
    assert_eq!(tsp["protocol"], "starprnt");
    assert_eq!(tsp["aliases"], serde_json::json!([]));
    assert!(index("generic-80mm") < index("TM-T88V"));
    assert!(index("TM-T88V") < index("TSP100IV"));
}

#[test]
fn a_profile_object_matches_the_profile_name() {
    let profile = profile::by_id("TM-T88V").expect("the profile exists");
    let object = serde_json::to_string(&profile).expect("the profile serializes");
    let by_object =
        common::preview(common::fixture(), &object, None).expect("the object profile resolves");
    let by_name = common::preview(common::fixture(), "TM-T88V", None).expect("the name resolves");
    assert_eq!(by_object, by_name);

    let padded = format!(" \n{object}");
    let by_padded = common::preview(common::fixture(), &padded, None)
        .expect("a profile object may start with whitespace");
    assert_eq!(by_padded, by_name);
}

#[test]
fn absent_options_match_the_default() {
    let document = Document::from_json(common::fixture()).expect("the fixture parses");
    let profile = profile::by_id("TM-T88V").expect("the profile exists");
    let expected = Encoder::new(&profile)
        .options(Options::default())
        .preview(&document)
        .expect("the facade draws the fixture");
    let actual = common::preview(common::fixture(), "TM-T88V", None).expect("the preview succeeds");
    assert_eq!(actual, expected);
}

#[test]
fn raster_options_match_the_facade() {
    let document = Document::from_json(common::fixture()).expect("the fixture parses");
    let profile = profile::by_id("TM-T88V").expect("the profile exists");
    let expected = Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .preview(&document)
        .expect("the facade draws the fixture");
    let actual = common::preview(common::fixture(), "TM-T88V", Some(r#"{"mode":"raster"}"#))
        .expect("the preview succeeds");
    assert_eq!(actual, expected);
}

#[test]
fn accessors_without_a_length_return_null() {
    let document = Document::from_json(common::fixture()).expect("the fixture parses");
    let profile = profile::by_id("TM-T88V").expect("the profile exists");
    let expected = Encoder::new(&profile)
        .preview(&document)
        .expect("the facade draws the fixture");
    let actual = common::preview_and_check_null_len(common::fixture(), "TM-T88V");
    assert_eq!(actual, expected);
}

#[test]
fn free_of_a_null_result_does_nothing() {
    common::free_null_is_a_no_op();
}

#[test]
fn null_result_accessors_are_safe() {
    common::null_result_accessors_are_safe();
}

#[test]
fn an_error_result_has_no_outputs_and_an_output_result_has_no_error() {
    let failed = r#"{"schema":2,"root":{"type":"text","content":"x"}}"#;
    let (bytes, json, error) = common::preview_sides(failed, "TM-T88V", None);
    assert!(bytes.is_empty(), "a failed preview returns no bytes");
    assert!(json.is_empty(), "a failed preview returns no report");
    let error = error.expect("a failed preview carries an error");
    assert_eq!(error["kind"], "schema");

    let (bytes, json, error) = common::preview_sides(common::fixture(), "TM-T88V", None);
    assert!(!bytes.is_empty(), "a preview returns the PNG");
    assert!(json.is_empty(), "a preview returns no report");
    assert!(error.is_none(), "a successful preview carries no error");
}
