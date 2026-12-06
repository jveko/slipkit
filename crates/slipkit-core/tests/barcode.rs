//! Barcode payload validation. Invalid barcodes are rejected before printing.

use slipkit_core::{Document, Error};

fn parse(kind: &str, data: &str) -> Result<Document, Error> {
    let data = serde_json::to_string(data).expect("a string serializes");
    Document::from_json(&format!(
        r#"{{"schema":1,"root":{{"type":"barcode","kind":"{kind}","data":{data}}}}}"#
    ))
}

fn reason(result: Result<Document, Error>) -> String {
    match result {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.data");
            reason
        }
        other => panic!("expected Error::Invalid, got {other:?}"),
    }
}

#[test]
fn upc_a_needs_11_or_12_digits_and_a_valid_check_digit() {
    assert!(parse("upca", "03600029145").is_ok());
    assert!(parse("upca", "036000291452").is_ok());
    assert_eq!(
        reason(parse("upca", "036000291453")),
        "UPC-A check digit must be 2, got 3"
    );
    assert_eq!(
        reason(parse("upca", "0360002914")),
        "UPC-A needs 11 or 12 digits, got 10"
    );
    assert_eq!(
        reason(parse("upca", "0360002914x")),
        "UPC-A takes digits only, got 'x'"
    );
}

#[test]
fn ean13_needs_12_or_13_digits_and_a_valid_check_digit() {
    assert!(parse("ean13", "400638133393").is_ok());
    assert!(parse("ean13", "4006381333931").is_ok());
    assert!(parse("ean13", "0360002914522").is_ok());
    assert_eq!(
        reason(parse("ean13", "4006381333932")),
        "EAN-13 check digit must be 1, got 2"
    );
    assert_eq!(
        reason(parse("ean13", "40063813339")),
        "EAN-13 needs 12 or 13 digits, got 11"
    );
    assert_eq!(
        reason(parse("ean13", "40063813339311")),
        "EAN-13 needs 12 or 13 digits, got 14"
    );
    assert_eq!(
        reason(parse("ean13", "40063813339x")),
        "EAN-13 takes digits only, got 'x'"
    );
}

#[test]
fn ean8_needs_7_or_8_digits_and_a_valid_check_digit() {
    assert!(parse("ean8", "9638507").is_ok());
    assert!(parse("ean8", "96385074").is_ok());
    assert_eq!(
        reason(parse("ean8", "96385075")),
        "EAN-8 check digit must be 4, got 5"
    );
    assert_eq!(
        reason(parse("ean8", "963850")),
        "EAN-8 needs 7 or 8 digits, got 6"
    );
    assert_eq!(
        reason(parse("ean8", "9638507x")),
        "EAN-8 takes digits only, got 'x'"
    );
}

#[test]
fn check_digit_vectors_match_the_standards() {
    for (kind, data) in [
        ("upca", "012345678905"),
        ("ean13", "9780306406157"),
        ("ean8", "55123457"),
    ] {
        assert!(parse(kind, data).is_ok(), "{kind} {data}");
    }
}

#[test]
fn code39_takes_its_base_alphabet_without_asterisks() {
    let alphabet = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%+-./";
    assert!(parse("code39", alphabet).is_ok());
    assert_eq!(
        reason(parse("code39", "abc")),
        "Code 39 takes A-Z, 0-9, space and $ % + - . /, got 'a'"
    );
    for data in ["*ABC", "AB*C", "ABC*"] {
        assert_eq!(
            reason(parse("code39", data)),
            "Code 39 data must not contain '*'"
        );
    }
    assert_eq!(
        reason(parse("code39", "AB,C")),
        "Code 39 takes A-Z, 0-9, space and $ % + - . /, got ','"
    );
    assert!(parse("code39", &"A".repeat(255)).is_ok());
    assert_eq!(
        reason(parse("code39", &"A".repeat(256))),
        "Code 39 accepts 1 to 255 characters, got 256"
    );
}

#[test]
fn itf_takes_an_even_number_of_digits_from_2_to_254() {
    assert!(parse("itf", "12").is_ok());
    assert!(parse("itf", &"1".repeat(254)).is_ok());
    assert_eq!(
        reason(parse("itf", "1")),
        "ITF needs 2 to 254 digits, got 1"
    );
    assert_eq!(
        reason(parse("itf", "12345")),
        "ITF needs an even number of digits, got 5"
    );
    assert_eq!(
        reason(parse("itf", &"1".repeat(255))),
        "ITF needs 2 to 254 digits, got 255"
    );
    assert_eq!(
        reason(parse("itf", "12x4")),
        "ITF takes digits only, got 'x'"
    );
}

#[test]
fn code128_takes_printable_ascii_within_the_escaped_limit() {
    for code in 32u8..=126 {
        let data = char::from(code).to_string();
        assert!(parse("code128", &data).is_ok(), "code {code}");
    }
    assert_eq!(
        reason(parse("code128", "\u{1f}")),
        "Code 128 takes printable ASCII from 32 to 126, got '\\u{1f}'"
    );
    assert_eq!(
        reason(parse("code128", "\u{7f}")),
        "Code 128 takes printable ASCII from 32 to 126, got '\\u{7f}'"
    );
    assert_eq!(
        reason(parse("code128", "é")),
        "Code 128 takes printable ASCII from 32 to 126, got 'é'"
    );

    // 251 letters and one brace is 255 bytes once the printer adds two framing
    // bytes and doubles the brace.
    let fitting = format!("{}{{", "A".repeat(251));
    assert!(parse("code128", &fitting).is_ok());
    let too_long = format!("{}{{", "A".repeat(252));
    assert_eq!(
        reason(parse("code128", &too_long)),
        "Code 128 payload is 256 bytes after escaping. The limit is 255 bytes"
    );
}
