//! The committed JSON Schema must match the Rust types.
#![cfg(feature = "schema")]

#[test]
fn committed_schema_is_up_to_date() {
    let generated = schemars::schema_for!(slipkit_core::Document);
    let mut generated = serde_json::to_string_pretty(&generated).unwrap();
    generated.push('\n');
    let committed = include_str!("../schema/document.schema.json");
    assert!(
        generated == committed,
        "schema/document.schema.json is stale; run `cargo xtask schema`"
    );
}

#[test]
fn schema_describes_nodes_and_lengths() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/document.schema.json")).unwrap();
    assert_eq!(schema["title"], "Document");
    assert!(schema["$defs"]["Node"].is_object());
    assert!(schema["$defs"]["Length"]["oneOf"].is_array());
}

#[test]
fn the_length_parser_and_schema_accept_the_same_strings() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/document.schema.json")).unwrap();
    let one_of = schema["$defs"]["Length"]["oneOf"].as_array().unwrap();
    let patterns: Vec<regex::Regex> = one_of[1..]
        .iter()
        .map(|branch| regex::Regex::new(branch["pattern"].as_str().unwrap()).unwrap())
        .collect();
    let cases = [
        "0%", "9%", "50%", "100%", "0ch", "1ch", "12ch", "9999ch", "50000ch", "60000ch", "64999ch",
        "65499ch", "65529ch", "65535ch", "+50%", "050%", "0100%", "00%", "+12ch", "012ch",
        "00012ch", "65536ch", "70000ch", "99999ch", "101%", "-1", "50", "%", "ch", "50 %", "50%ch",
        "12CH", "",
    ];
    for case in cases {
        let parser_ok = serde_json::from_value::<slipkit_core::model::Length>(
            serde_json::Value::String(case.into()),
        )
        .is_ok();
        let schema_ok = patterns.iter().any(|pattern| pattern.is_match(case));
        assert_eq!(parser_ok, schema_ok, "{case:?}");
    }
}

#[test]
fn the_schema_integer_branch_allows_integral_floats_the_parser_rejects() {
    let schema: serde_json::Value =
        serde_json::from_str(include_str!("../schema/document.schema.json")).unwrap();
    let one_of = schema["$defs"]["Length"]["oneOf"].as_array().unwrap();
    let integer = &one_of[0];
    assert_eq!(integer["type"], "integer");
    assert_eq!(integer["minimum"], 0);
    assert_eq!(integer["maximum"], 65_535);
    for json in ["384.0", "1e2", "-0"] {
        let value: serde_json::Value = serde_json::from_str(json).unwrap();
        assert!(
            serde_json::from_value::<slipkit_core::model::Length>(value.clone()).is_err(),
            "should reject: {value}"
        );
    }
}
