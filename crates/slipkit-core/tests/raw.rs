//! The raw command node.

#![cfg(feature = "builtin-profiles")]

use base64::Engine as _;
use slipkit_core::model::{Font, Node, TextAlign};
use slipkit_core::protocol::Op;
use slipkit_core::{Document, Error, Options, lower, profile, to_ops};

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

fn reset_escpos() -> [Op; 10] {
    [
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        Op::MotionUnits {
            horizontal: 180,
            vertical: 180,
        },
        Op::Bold(false),
        Op::Underline(false),
        Op::Invert(false),
        Op::Size {
            width: 1,
            height: 1,
        },
        Op::Font(Font::A),
        Op::Align(TextAlign::Left),
        Op::LineSpacingDefault,
    ]
}

fn reset_starprnt() -> [Op; 11] {
    [
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        Op::MotionUnits {
            horizontal: 203,
            vertical: 203,
        },
        Op::Bold(false),
        Op::Underline(false),
        Op::Invert(false),
        Op::Size {
            width: 1,
            height: 1,
        },
        Op::Font(Font::A),
        Op::Align(TextAlign::Left),
        Op::LineSpacingDefault,
        Op::Unknown(vec![0x1B, b'z', 1]),
    ]
}

#[test]
fn parses_both_payloads_and_one_payload() {
    let both = document(r#"{"schema":1,"root":{"type":"raw","escpos":"AQID","starprnt":"BAUG"}}"#);
    assert!(matches!(both.root, Node::Raw(_)));
    let one = document(r#"{"schema":1,"root":{"type":"raw","escpos":"AQID"}}"#);
    assert!(matches!(one.root, Node::Raw(_)));
}

#[test]
fn a_single_protocol_payload_omits_the_other_field() {
    let escpos = document(r#"{"schema":1,"root":{"type":"raw","escpos":"AQID"}}"#);
    assert_eq!(
        escpos.to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"raw","escpos":"AQID"}}"#
    );
    let starprnt = document(r#"{"schema":1,"root":{"type":"raw","starprnt":"AQID"}}"#);
    assert_eq!(
        starprnt.to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"raw","starprnt":"AQID"}}"#
    );
}

#[test]
fn rejects_unknown_fields() {
    let error =
        Document::from_json(r#"{"schema":1,"root":{"type":"raw","escpos":"AQID","usb":"AA=="}}"#)
            .unwrap_err();
    assert!(matches!(error, Error::Json(_)));
}

#[test]
fn rejects_no_payload() {
    let error = Document::from_json(r#"{"schema":1,"root":{"type":"raw"}}"#).unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert!(error.to_string().contains("escpos or starprnt"));
}

#[test]
fn accepts_exactly_65536_bytes_and_rejects_65537() {
    let at_limit = base64::engine::general_purpose::STANDARD.encode(vec![0_u8; 65_536]);
    let accepted = format!(r#"{{"schema":1,"root":{{"type":"raw","escpos":"{at_limit}"}}}}"#);
    assert!(Document::from_json(&accepted).is_ok());

    let too_large = base64::engine::general_purpose::STANDARD.encode(vec![0_u8; 65_537]);
    let json = format!(r#"{{"schema":1,"root":{{"type":"raw","escpos":"{too_large}"}}}}"#);
    let error = Document::from_json(&json).unwrap_err();
    assert_eq!(error.path(), Some("root.escpos"));
    assert!(error.to_string().contains("at most 65536 bytes"));
}

#[test]
fn rejects_an_oversized_base64_text_before_decoding() {
    // A valid oversized payload gives the same byte count and path from the
    // length check as from the decoded check.
    let payload = base64::engine::general_purpose::STANDARD.encode(vec![0_u8; 70_000]);
    assert!(payload.len() > 87_384, "test payload must exceed the limit");
    let json = format!(r#"{{"schema":1,"root":{{"type":"raw","escpos":"{payload}"}}}}"#);
    let error = Document::from_json(&json).unwrap_err();
    assert_eq!(error.path(), Some("root.escpos"));
    assert!(
        error
            .to_string()
            .contains("is 70000 bytes. A raw payload holds at most 65536 bytes"),
        "{error}"
    );

    // A longer run of invalid base64 is still rejected for its length, not by
    // the decoder.
    let invalid = "!".repeat(88_000);
    let json = format!(r#"{{"schema":1,"root":{{"type":"raw","escpos":"{invalid}"}}}}"#);
    let error = Document::from_json(&json).unwrap_err();
    assert_eq!(error.path(), Some("root.escpos"));
    assert!(error.to_string().contains("at most 65536 bytes"), "{error}");
    assert!(!error.to_string().contains("must be base64"), "{error}");
}

#[test]
fn rejects_empty_and_invalid_payloads() {
    let empty =
        Document::from_json(r#"{"schema":1,"root":{"type":"raw","escpos":""}}"#).unwrap_err();
    assert_eq!(empty.path(), Some("root.escpos"));
    assert!(empty.to_string().contains("must not be empty"));

    let invalid =
        Document::from_json(r#"{"schema":1,"root":{"type":"raw","escpos":"!!!!"}}"#).unwrap_err();
    assert_eq!(invalid.path(), Some("root.escpos"));
    assert!(invalid.to_string().contains("must be base64"));
}

#[test]
fn rejects_an_invalid_starprnt_payload_at_its_own_path() {
    let error =
        Document::from_json(r#"{"schema":1,"root":{"type":"raw","starprnt":"!!!!"}}"#).unwrap_err();
    assert_eq!(error.path(), Some("root.starprnt"));
    assert!(error.to_string().contains("must be base64"));
}

#[test]
fn rejects_raw_inside_a_row_at_any_depth() {
    let direct = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"raw","escpos":"AQID"}]}}"#;
    match Document::from_json(direct) {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.children[0]");
            assert_eq!(reason, "raw cannot be inside a row");
        }
        other => panic!("expected a row error, got {other:?}"),
    }
    let nested = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"column","children":[{"type":"raw","escpos":"AQID"}]}]}}"#;
    match Document::from_json(nested) {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.children[0].children[0]");
            assert_eq!(reason, "raw cannot be inside a row");
        }
        other => panic!("expected a nested row error, got {other:?}"),
    }
}

#[test]
fn escpos_reset_follows_the_raw_node() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi"},
            {"type":"raw","escpos":"AQID"},
            {"type":"text","content":"Hi"}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    let ops = to_ops(&document, &profile, &Options::default()).unwrap();
    let at = ops
        .iter()
        .position(|op| *op == Op::Unknown(vec![1, 2, 3]))
        .unwrap();
    assert!(ops[..at].contains(&Op::Text(String::from("Hi"))));
    let reset = &ops[at + 1..at + 11];
    assert_eq!(reset, &reset_escpos());
    assert!(ops[at + 11..].contains(&Op::Text(String::from("Hi"))));
    assert_eq!(
        slipkit_core::protocol::encode(reset, &profile).unwrap(),
        vec![
            0x1C, 0x2E, 0x1B, 0x52, 0x00, 0x1D, 0x50, 0xB4, 0xB4, 0x1B, 0x45, 0x00, 0x1B, 0x2D,
            0x00, 0x1D, 0x42, 0x00, 0x1D, 0x21, 0x00, 0x1B, 0x4D, 0x00, 0x1B, 0x61, 0x00, 0x1B,
            0x32,
        ]
    );
}

#[test]
fn starprnt_reset_follows_the_raw_node() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi"},
            {"type":"raw","starprnt":"AQID"},
            {"type":"text","content":"Hi"}]}}"#,
    );
    let profile = profile::by_id("TSP100IV").unwrap();
    let ops = to_ops(&document, &profile, &Options::default()).unwrap();
    let at = ops
        .iter()
        .position(|op| *op == Op::Unknown(vec![1, 2, 3]))
        .unwrap();
    let reset = &ops[at + 1..at + 12];
    assert_eq!(reset, &reset_starprnt());
    assert_eq!(
        slipkit_core::protocol::encode(reset, &profile).unwrap(),
        vec![
            0x1B, 0x71, 0x1B, 0x24, 0x00, 0x1B, 0x52, 0x00, 0x1B, 0x46, 0x1B, 0x2D, 0x00, 0x1B,
            0x35, 0x1B, 0x69, 0x00, 0x00, 0x1B, 0x1E, 0x46, 0x00, 0x1B, 0x1D, 0x61, 0x00, 0x1B,
            0x7A, 0x01,
        ]
    );
}

#[test]
fn styled_text_after_a_raw_node_is_styled_again() {
    for (id, field) in [("TM-T88V", "escpos"), ("TSP100IV", "starprnt")] {
        // The text after the node sits in a row at column zero. A centered
        // line in a column starts with padding spaces, and the padding turns
        // every style off and on again, which hides a reset that kept the
        // style. At column zero the only op that can set a style is the run
        // itself.
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"column","children":[
                {{"type":"text","content":"Before","style":{{"bold":true,"underline":true,"invert":true,"size":[2,2],"font":"b","align":"center"}}}},
                {{"type":"raw","{field}":"AQID"}},
                {{"type":"row","children":[
                    {{"type":"text","content":"After","style":{{"bold":true,"underline":true,"invert":true,"size":[2,2],"font":"b","align":"center"}}}}]}}]}}}}"#
        );
        let document = document(&json);
        let profile = profile::by_id(id).unwrap();
        let ops = to_ops(&document, &profile, &Options::default()).unwrap();
        let at = ops
            .iter()
            .position(|op| *op == Op::Unknown(vec![1, 2, 3]))
            .unwrap();
        let reset_len = match profile.protocol {
            slipkit_core::profile::Protocol::EscPos => reset_escpos().len(),
            slipkit_core::profile::Protocol::StarPrnt => reset_starprnt().len(),
            _ => unreachable!("two protocols"),
        };
        let after_reset = at + 1 + reset_len;
        let next_text = ops[after_reset..]
            .iter()
            .position(|op| matches!(op, Op::Text(text) if text == "After"))
            .map(|offset| after_reset + offset)
            .unwrap();
        // Alignment is layout, not an op, so the style ops are the ones a
        // reset must repeat before the next text prints.
        let restyled = &ops[after_reset..next_text];
        for expected in [
            Op::Bold(true),
            Op::Underline(true),
            Op::Invert(true),
            Op::Size {
                width: 2,
                height: 2,
            },
            Op::Font(Font::B),
        ] {
            assert!(
                restyled.contains(&expected),
                "{id}: {expected:?} not re-sent after the raw node: {restyled:?}"
            );
        }
    }
}

#[test]
fn missing_active_protocol_names_the_protocol_and_path() {
    let escpos_only = document(r#"{"schema":1,"root":{"type":"raw","escpos":"AQID"}}"#);
    let star = profile::by_id("TSP100IV").unwrap();
    match to_ops(&escpos_only, &star, &Options::default()) {
        Err(Error::Unsupported { path, reason }) => {
            assert_eq!(path.as_deref(), Some("root"));
            assert!(reason.contains("StarPRNT"));
        }
        other => panic!("expected a StarPRNT error, got {other:?}"),
    }
    let star_only = document(r#"{"schema":1,"root":{"type":"raw","starprnt":"AQID"}}"#);
    let escpos = profile::by_id("TM-T88V").unwrap();
    match to_ops(&star_only, &escpos, &Options::default()) {
        Err(Error::Unsupported { path, reason }) => {
            assert_eq!(path.as_deref(), Some("root"));
            assert!(reason.contains("ESC/POS"));
        }
        other => panic!("expected an ESC/POS error, got {other:?}"),
    }
}

#[test]
fn the_report_lists_raw_commands_in_order_with_json_names() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"raw","escpos":"AQID"},
            {"type":"raw","escpos":"BAUG"}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    let lowered = lower(&document, &profile, &Options::default(), None).unwrap();
    assert_eq!(lowered.report.raw_commands.len(), 2);
    assert_eq!(lowered.report.raw_commands[0].node, "root.children[0]");
    assert_eq!(lowered.report.raw_commands[0].bytes, 3);
    assert_eq!(lowered.report.raw_commands[1].node, "root.children[1]");
    assert_eq!(lowered.report.raw_commands[1].bytes, 3);
    let value = serde_json::to_value(&lowered.report.raw_commands[0]).unwrap();
    assert_eq!(value["node"].as_str(), Some("root.children[0]"));
    assert_eq!(value["bytes"].as_u64(), Some(3));
}

#[test]
fn a_raw_node_at_the_end_still_resets() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi"},
            {"type":"raw","escpos":"AQID"}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    let ops = to_ops(&document, &profile, &Options::default()).unwrap();
    let at = ops
        .iter()
        .position(|op| *op == Op::Unknown(vec![1, 2, 3]))
        .unwrap();
    assert_eq!(&ops[at + 1..], &reset_escpos());
}

#[test]
fn every_builtin_profile_encodes_raw_and_feed() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"raw","escpos":"AQID","starprnt":"BAUG"},
            {"type":"feed","lines":1}]}}"#,
    );
    for profile in profile::builtin().unwrap() {
        let ops = to_ops(&document, profile, &Options::default()).unwrap();
        let bytes = slipkit_core::protocol::encode(&ops, profile).unwrap();
        let (payload, tail): (&[u8], &[u8]) = match profile.protocol {
            slipkit_core::profile::Protocol::EscPos => (&[1, 2, 3], &[0x1B, 0x32]),
            slipkit_core::profile::Protocol::StarPrnt => (&[4, 5, 6], &[0x1B, 0x7A, 0x01]),
            _ => unreachable!("two protocols"),
        };
        assert!(
            bytes.windows(payload.len()).any(|window| window == payload),
            "{} payload",
            profile.id
        );
        assert!(
            bytes.windows(tail.len()).any(|window| window == tail),
            "{} reset",
            profile.id
        );
    }
}

#[test]
fn raw_then_text_resends_the_code_page_and_line_spacing() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi"},
            {"type":"raw","escpos":"G3QF"},
            {"type":"text","content":"Hi"}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    let ops = to_ops(&document, &profile, &Options::default()).unwrap();
    let at = ops
        .iter()
        .position(|op| *op == Op::Unknown(vec![0x1B, 0x74, 0x05]))
        .unwrap();
    let next_text = ops
        .iter()
        .enumerate()
        .skip(at + 1)
        .find(|(_, op)| matches!(op, Op::Text(text) if text.as_str() == "Hi"))
        .map(|(index, _)| index)
        .unwrap();
    let between = &ops[at + 1..next_text];
    assert!(between.iter().any(|op| matches!(op, Op::CodePage(_))));
    assert!(between.iter().any(|op| matches!(op, Op::LineSpacing(_))));
}

#[test]
fn a_starprnt_feed_after_raw_uses_the_default_advance() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi","style":{"size":[2,2]}},
            {"type":"raw","starprnt":"AQID"},
            {"type":"feed","lines":3}]}}"#,
    );
    let profile = profile::by_id("TSP100IV").unwrap();
    let ops = to_ops(&document, &profile, &Options::default()).unwrap();
    let bytes = slipkit_core::protocol::encode(&ops, &profile).unwrap();
    assert!(bytes.ends_with(&[0x1B, 0x61, 0x03]), "{bytes:02X?}");
    assert!(
        !bytes.windows(3).any(|window| window == [0x1B, 0x49, 0x90]),
        "the feed reused the double-height advance"
    );
}
