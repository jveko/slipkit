//! The builder through the facade.

#![cfg(all(
    feature = "preview",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

use slipkit::ui::*;
use slipkit::{Encoder, Receipt, profile};

#[test]
fn encode_and_preview_take_a_receipt() {
    let receipt = Receipt::new().child(text("Hello").bold());
    let profile = profile::by_id("TM-T88V").unwrap();
    let output = Encoder::new(&profile).encode(&receipt).unwrap();
    assert!(output.bytes.starts_with(b"\x1B@"));
    let png = Encoder::new(&profile).preview(&receipt).unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
}

#[test]
fn a_receipt_from_json_is_a_receipt() {
    let receipt =
        Receipt::from_json(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#).unwrap();
    assert_eq!(
        receipt.to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#
    );
}

#[test]
fn the_raw_builder_is_exported() {
    let _: slipkit::Node = slipkit::ui::raw().escpos(&[1]).into();
}
