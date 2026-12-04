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
