//! Document format: parsing, serialization and validation rules.

use slipkit_core::model::{AlignItems, Container, Length, Text};
use slipkit_core::{Document, Error, Node, SCHEMA_VERSION};

const RECEIPT: &str = include_str!("fixtures/receipt.json");

fn parse(json: &str) -> Result<Document, Error> {
    Document::from_json(json)
}

fn with_children(children: &str) -> String {
    format!(r#"{{"schema": 1, "root": {{"type": "column", "children": [{children}]}}}}"#)
}

fn invalid_path(result: Result<Document, Error>) -> String {
    match result {
        Err(Error::Invalid { path, .. }) => path,
        other => panic!("expected Error::Invalid, got {other:?}"),
    }
}

fn invalid_reason(result: Result<Document, Error>) -> String {
    match result {
        Err(Error::Invalid { reason, .. }) => reason,
        other => panic!("expected Error::Invalid, got {other:?}"),
    }
}

#[test]
fn fixture_round_trips_through_json() {
    let document = parse(RECEIPT).expect("fixture parses");
    let compact = document.to_json().unwrap();
    let pretty = document.to_json_pretty().unwrap();
    assert_eq!(parse(&compact).unwrap(), document);
    assert_eq!(parse(&pretty).unwrap(), document);
}

#[test]
fn fixture_keeps_flex_and_inherited_text_style() {
    let document = parse(RECEIPT).unwrap();
    let Node::Column(root) = &document.root else {
        panic!("root is a column");
    };
    let Node::Row(total) = &root.children[3] else {
        panic!("fourth child is a row");
    };
    assert_eq!(total.style.bold, Some(true));
    let Node::Row(line) = &root.children[2] else {
        panic!("third child is a row");
    };
    let Node::Text(price) = &line.children[1] else {
        panic!("price is text");
    };
    assert_eq!(price.style.width, Some(Length::Chars(12)));
}

#[test]
fn new_document_uses_current_schema() {
    let document = Document::new(Node::Text(Text {
        content: "hi".into(),
        style: Default::default(),
    }));
    assert_eq!(document.schema, SCHEMA_VERSION);
    assert_eq!(
        document.to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"text","content":"hi"}}"#
    );
}

#[test]
fn empty_style_and_children_are_omitted() {
    let document = Document::new(Node::Column(Container::default()));
    assert_eq!(
        document.to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"column"}}"#
    );
}

#[test]
fn newer_schema_is_reported_before_unknown_fields() {
    let result = parse(r#"{"schema": 2, "root": {"type": "hologram"}}"#);
    assert!(matches!(
        result,
        Err(Error::Schema {
            found: 2,
            supported: 1
        })
    ));
}

#[test]
fn unknown_fields_are_rejected() {
    for json in [
        r#"{"schema": 1, "root": {"type": "column"}, "extra": true}"#,
        r#"{"schema": 1, "root": {"type": "text", "content": "x", "colour": "red"}}"#,
        r#"{"schema": 1, "root": {"type": "text", "content": "x", "style": {"blod": true}}}"#,
        r#"{"schema": 1, "root": {"type": "hologram"}}"#,
    ] {
        assert!(
            matches!(parse(json), Err(Error::Json(_))),
            "should reject: {json}"
        );
    }
}

#[test]
fn length_accepts_dots_percent_and_chars() {
    let cases = [
        ("384", Length::Dots(384)),
        (r#""50%""#, Length::Percent(50)),
        (r#""100%""#, Length::Percent(100)),
        (r#""12ch""#, Length::Chars(12)),
    ];
    for (json, expected) in cases {
        let parsed: Length = serde_json::from_str(json).unwrap();
        assert_eq!(parsed, expected, "{json}");
        assert_eq!(serde_json::to_string(&parsed).unwrap(), json);
    }
}

#[test]
fn length_rejects_bad_values() {
    for json in [r#""101%""#, "-1", "70000", r#""12px""#, r#""%""#, "1.5"] {
        assert!(
            serde_json::from_str::<Length>(json).is_err(),
            "should reject: {json}"
        );
    }
}

#[test]
fn magnification_must_be_one_to_eight() {
    let json = with_children(r#"{"type": "text", "content": "x", "style": {"size": [9, 1]}}"#);
    assert_eq!(invalid_path(parse(&json)), "root.children[0].style.size");
}

#[test]
fn qr_module_and_barcode_height_are_bounded() {
    let qr = with_children(r#"{"type": "qr", "data": "x", "module": 0}"#);
    assert_eq!(invalid_path(parse(&qr)), "root.children[0].module");

    let barcode =
        with_children(r#"{"type": "barcode", "kind": "ean13", "data": "1", "height": 300}"#);
    assert_eq!(invalid_path(parse(&barcode)), "root.children[0].height");
}

#[test]
fn qr_data_must_fit_the_largest_symbol_at_its_ecc() {
    let qr = |len: usize, ecc: &str| {
        let data = "x".repeat(len);
        with_children(&format!(r#"{{"type": "qr", "data": "{data}"{ecc}}}"#))
    };
    assert!(
        parse(&qr(2331, "")).is_ok(),
        "default ecc m holds 2331 bytes"
    );
    assert_eq!(invalid_path(parse(&qr(2332, ""))), "root.children[0].data");
    assert_eq!(
        invalid_reason(parse(&qr(2332, ""))),
        "is 2332 bytes. A QR code with error correction level M holds at most 2331 bytes"
    );
    assert!(parse(&qr(2953, r#", "ecc": "l""#)).is_ok());
    assert_eq!(
        invalid_path(parse(&qr(1274, r#", "ecc": "h""#))),
        "root.children[0].data"
    );
}

#[test]
fn payloads_must_not_be_empty() {
    for node in [
        r#"{"type": "qr", "data": ""}"#,
        r#"{"type": "barcode", "kind": "code128", "data": ""}"#,
        r#"{"type": "image", "data": ""}"#,
    ] {
        assert_eq!(
            invalid_path(parse(&with_children(node))),
            "root.children[0].data"
        );
    }
}

#[test]
fn drawer_pin_is_two_or_five() {
    assert!(parse(&with_children(r#"{"type": "drawer", "pin": 5}"#)).is_ok());
    let json = with_children(r#"{"type": "drawer", "pin": 3}"#);
    assert_eq!(invalid_path(parse(&json)), "root.children[0].pin");
}

#[test]
fn control_nodes_cannot_sit_inside_a_row() {
    for control in [
        r#"{"type": "cut"}"#,
        r#"{"type": "feed", "lines": 1}"#,
        r#"{"type": "drawer"}"#,
    ] {
        let json = with_children(&format!(
            r#"{{"type": "row", "children": [{{"type": "text", "content": "x"}}, {control}]}}"#
        ));
        assert_eq!(invalid_path(parse(&json)), "root.children[0].children[1]");
    }
}

#[test]
fn control_nodes_cannot_sit_in_a_column_nested_in_a_row() {
    let json = with_children(
        r#"{"type": "row", "children": [{"type": "column", "children": [{"type": "cut"}]}]}"#,
    );
    assert_eq!(
        invalid_path(parse(&json)),
        "root.children[0].children[0].children[0]"
    );
}

#[test]
fn deserializing_through_serde_also_validates() {
    let json = with_children(r#"{"type": "text", "content": "x", "style": {"size": [9, 1]}}"#);
    let error = serde_json::from_str::<Document>(&json).unwrap_err();
    assert!(
        error.to_string().contains("root.children[0].style.size"),
        "{error}"
    );
}

#[test]
fn errors_have_readable_messages() {
    let json = with_children(r#"{"type": "text", "content": "x", "style": {"size": [0, 2]}}"#);
    let message = parse(&json).unwrap_err().to_string();
    assert_eq!(
        message,
        "root.children[0].style.size: each value must be from 1 to 8, got [0, 2]"
    );
}

#[test]
fn align_self_round_trips() {
    let json =
        with_children(r#"{"type": "text", "content": "x", "style": {"align_self": "center"}}"#);
    let document = parse(&json).unwrap();
    let Node::Column(root) = &document.root else {
        panic!("root")
    };
    let Node::Text(text) = &root.children[0] else {
        panic!("text")
    };
    assert_eq!(text.style.align_self, Some(AlignItems::Center));
    assert!(
        document
            .to_json()
            .unwrap()
            .contains(r#""align_self":"center""#)
    );
}

#[test]
fn align_self_rejects_unknown_values() {
    let json =
        with_children(r#"{"type": "text", "content": "x", "style": {"align_self": "middle"}}"#);
    assert!(matches!(parse(&json), Err(Error::Json(_))));
}

#[test]
fn text_rejects_control_characters_except_line_breaks() {
    for (content, character) in [
        ("a\\tb", "'\\t'"),
        ("a\\u001bb", "'\\u{1b}'"),
        ("a\\rb", "'\\r'"),
        ("a\\r\\nb", "'\\r'"),
    ] {
        let json = with_children(&format!(r#"{{"type": "text", "content": "{content}"}}"#));
        assert_eq!(invalid_path(parse(&json)), "root.children[0].content");
        match parse(&json) {
            Err(Error::Invalid { reason, .. }) => {
                assert!(reason.contains("\\n"));
                assert!(reason.ends_with(character), "{reason}");
            }
            other => panic!("expected an invalid error, got {other:?}"),
        }
    }
    assert!(parse(&with_children(r#"{"type": "text", "content": "a\nb"}"#)).is_ok());

    for (fill, character) in [("\\n", "'\\n'"), ("\\t", "'\\t'")] {
        let json = with_children(&format!(r#"{{"type": "divider", "char": "{fill}"}}"#));
        assert_eq!(invalid_path(parse(&json)), "root.children[0].char");
        match parse(&json) {
            Err(Error::Invalid { reason, .. }) => assert!(reason.ends_with(character), "{reason}"),
            other => panic!("expected an invalid error, got {other:?}"),
        }
    }
}

#[test]
fn image_data_must_be_base64() {
    let json = with_children(r#"{"type": "image", "data": "not base64!"}"#);
    assert_eq!(invalid_path(parse(&json)), "root.children[0].data");
    assert!(parse(&with_children(r#"{"type": "image", "data": "AA=="}"#)).is_ok());
}
