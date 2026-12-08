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
