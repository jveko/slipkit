//! ESC/POS decoding, and the round-trip property `decode(encode(ops)) == ops`.
#![cfg(feature = "builtin-profiles")]

use proptest::prelude::*;
use slipkit_core::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
use slipkit_core::profile::{self, Profile};
use slipkit_core::protocol::escpos::{decode, encode};
use slipkit_core::protocol::{Bitmap, Op};

fn tm_t88v() -> Profile {
    profile::by_id("TM-T88V").unwrap()
}

#[test]
fn decodes_text_lines_and_styles() {
    let bytes = b"\x1b@\x1bE\x01TOTAL\x1bE\x00  56.000\n";
    assert_eq!(
        decode(bytes, &tm_t88v()),
        [
            Op::Init,
            Op::Bold(true),
            Op::Text("TOTAL".into()),
            Op::Bold(false),
            Op::Text("  56.000".into()),
            Op::LineFeed,
        ]
    );
}

#[test]
fn decodes_text_in_the_selected_code_page() {
    let bytes = b"caf\x82\x1bt\x10caf\xe9";
    assert_eq!(
        decode(bytes, &tm_t88v()),
        [
            Op::Text("café".into()),
            Op::CodePage(16),
            Op::Text("café".into()),
        ]
    );
}

#[test]
fn unknown_commands_are_kept_whole() {
    // GS ( L (graphics) is length-prefixed; ESC G (double strike) has one parameter.
    let graphics = [0x1D, b'(', b'L', 2, 0, 48, 69];
    let mut bytes = graphics.to_vec();
    bytes.extend([0x1B, b'G', 1]);
    bytes.extend(b"ok");
    let mut expected_unknown = graphics.to_vec();
    expected_unknown.extend([0x1B, b'G', 1]);
    assert_eq!(
        decode(&bytes, &tm_t88v()),
        [Op::Unknown(expected_unknown), Op::Text("ok".into())]
    );
}

#[test]
fn truncated_input_does_not_panic() {
    let printer = tm_t88v();
    let full = encode(
        &[
            Op::Qr {
                data: "hello".into(),
                module: 4,
                ecc: Ecc::Q,
            },
            Op::Raster(Bitmap::from_data(8, 2, vec![0xAA, 0x55]).unwrap()),
        ],
        &printer,
    )
    .unwrap();
    for end in 0..full.len() {
        let _ = decode(&full[..end], &printer);
    }
}

fn text() -> impl Strategy<Value = String> {
    // ASCII plus characters CP437 can print.
    proptest::string::string_regex("[ -~éèüñÅ£¥ßµ±°]{1,24}").unwrap()
}

fn op() -> impl Strategy<Value = Op> {
    let barcode = (text_ascii(), any::<u8>(), hri()).prop_map(|(data, height, hri)| Op::Barcode {
        kind: BarcodeKind::Code128,
        data,
        height,
        hri,
    });
    let bitmap = (1u16..=8, 1u16..=16)
        .prop_flat_map(|(width_bytes, height)| {
            let len = usize::from(width_bytes) * usize::from(height);
            proptest::collection::vec(any::<u8>(), len)
                .prop_map(move |data| Bitmap::from_data(width_bytes * 8, height, data).unwrap())
        })
        .prop_map(Op::Raster);
    prop_oneof![
        Just(Op::Init),
        any::<bool>().prop_map(Op::Bold),
        any::<bool>().prop_map(Op::Underline),
        any::<bool>().prop_map(Op::Invert),
        (1u8..=8, 1u8..=8).prop_map(|(width, height)| Op::Size { width, height }),
        prop_oneof![Just(Font::A), Just(Font::B)].prop_map(Op::Font),
        prop_oneof![
            Just(TextAlign::Left),
            Just(TextAlign::Center),
            Just(TextAlign::Right)
        ]
        .prop_map(Op::Align),
        any::<u8>().prop_map(Op::LineSpacing),
        Just(Op::LineSpacingDefault),
        text().prop_map(Op::Text),
        Just(Op::LineFeed),
        any::<u8>().prop_map(Op::FeedLines),
        any::<u8>().prop_map(Op::FeedDots),
        bitmap,
        (text_ascii(), 1u8..=16, ecc()).prop_map(|(data, module, ecc)| Op::Qr {
            data,
            module,
            ecc
        }),
        barcode,
        prop_oneof![Just(CutMode::Full), Just(CutMode::Partial)].prop_map(Op::Cut),
        (prop_oneof![Just(2u8), Just(5u8)], 0u16..=255, 0u16..=255).prop_map(|(pin, on, off)| {
            Op::Drawer {
                pin,
                on_ms: on * 2,
                off_ms: off * 2,
            }
        }),
    ]
}

fn text_ascii() -> impl Strategy<Value = String> {
    proptest::string::string_regex("[ -~]{1,40}").unwrap()
}

fn ecc() -> impl Strategy<Value = Ecc> {
    prop_oneof![Just(Ecc::L), Just(Ecc::M), Just(Ecc::Q), Just(Ecc::H)]
}

fn hri() -> impl Strategy<Value = Hri> {
    prop_oneof![
        Just(Hri::None),
        Just(Hri::Above),
        Just(Hri::Below),
        Just(Hri::Both)
    ]
}

/// Adjacent text ops print the same as one, so the decoder merges them.
fn merge_text(ops: Vec<Op>) -> Vec<Op> {
    let mut merged: Vec<Op> = Vec::with_capacity(ops.len());
    for op in ops {
        match (merged.last_mut(), op) {
            (Some(Op::Text(previous)), Op::Text(next)) => previous.push_str(&next),
            (_, op) => merged.push(op),
        }
    }
    merged
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn decode_reverses_encode(ops in proptest::collection::vec(op(), 0..32)) {
        let printer = tm_t88v();
        let bytes = encode(&ops, &printer).unwrap();
        prop_assert_eq!(decode(&bytes, &printer), merge_text(ops));
    }

    #[test]
    fn decode_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
        let _ = decode(&bytes, &tm_t88v());
    }
}
