//! ESC/POS decoding, and the round-trip property
//! `decode(encode(ops)) == merge_text(ops)`.
#![cfg(feature = "builtin-profiles")]

use proptest::prelude::*;
use slipkit_core::Error;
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
fn code128_set_c_round_trips() {
    let ops = [Op::Barcode {
        kind: BarcodeKind::Code128,
        data: "123456".into(),
        height: 80,
        hri: Hri::Below,
        module: 3,
    }];
    let bytes = encode(&ops, &tm_t88v()).unwrap();
    assert_eq!(decode(&bytes, &tm_t88v()), ops);
    assert_eq!(bytes[13..], [b'{', b'C', 12, 34, 56]);
}

#[test]
fn barcode_writes_the_module_and_round_trips_it() {
    let ops = [Op::Barcode {
        kind: BarcodeKind::Ean8,
        data: "9638507".into(),
        height: 80,
        hri: Hri::None,
        module: 2,
    }];
    let bytes = encode(&ops, &tm_t88v()).unwrap();
    assert_eq!(
        bytes,
        [
            0x1D, 0x77, 2, 0x1D, 0x68, 80, 0x1D, 0x48, 0, 0x1D, 0x6B, 68, 7, b'9', b'6', b'3',
            b'8', b'5', b'0', b'7'
        ]
    );
    assert_eq!(decode(&bytes, &tm_t88v()), ops);
}

#[test]
fn a_module_outside_the_range_is_unsupported() {
    for module in [1u8, 7] {
        let op = Op::Barcode {
            kind: BarcodeKind::Ean8,
            data: "9638507".into(),
            height: 80,
            hri: Hri::None,
            module,
        };
        assert!(matches!(
            encode(core::slice::from_ref(&op), &tm_t88v()),
            Err(Error::Unsupported { .. })
        ));
    }
}

#[test]
fn reset_restores_the_default_module() {
    let bytes = [
        0x1D, 0x77, 5, 0x1B, 0x40, 0x1D, 0x68, 80, 0x1D, 0x48, 0, 0x1D, 0x6B, 68, 7, b'9', b'6',
        b'3', b'8', b'5', b'0', b'7',
    ];
    let ops = decode(&bytes, &tm_t88v());
    assert!(matches!(ops.last(), Some(Op::Barcode { module: 3, .. })));
}

#[test]
fn a_stream_without_gs_w_uses_the_default_module() {
    let bytes = [0x1D, 0x6B, 68, 7, b'9', b'6', b'3', b'8', b'5', b'0', b'7'];
    assert!(matches!(
        decode(&bytes, &tm_t88v()).last(),
        Some(Op::Barcode { module: 3, .. })
    ));
}

#[test]
fn a_foreign_module_is_kept() {
    let bytes = [
        0x1D, 0x77, 7, 0x1D, 0x6B, 68, 7, b'9', b'6', b'3', b'8', b'5', b'0', b'7',
    ];
    assert!(matches!(
        decode(&bytes, &tm_t88v()).last(),
        Some(Op::Barcode { module: 7, .. })
    ));
}

#[test]
fn a_foreign_c_pair_above_99_stops_expansion() {
    let bytes = [0x1D, 0x6B, 73, 7, b'{', b'C', 12, b'{', b'B', b'A', b'B'];
    let ops = decode(&bytes, &tm_t88v());
    assert!(matches!(&ops[..], [Op::Barcode { data, .. }] if data == "12{BAB"));
}

#[test]
fn a_foreign_c_code_word_at_99_expands_and_100_stops() {
    let bytes = [0x1D, 0x6B, 73, 5, b'{', b'C', 0, 99, 100];
    let ops = decode(&bytes, &tm_t88v());
    assert!(matches!(&ops[..], [Op::Barcode { data, .. }] if data == "0099d"));
}

#[test]
fn a_foreign_c_odd_trailing_code_word_expands() {
    let bytes = [0x1D, 0x6B, 73, 5, b'{', b'C', 12, 34, 5];
    let ops = decode(&bytes, &tm_t88v());
    assert!(matches!(&ops[..], [Op::Barcode { data, .. }] if data == "123405"));
}

#[test]
fn text_mode_setup_round_trips() {
    let ops = vec![
        Op::Init,
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        Op::MotionUnits {
            horizontal: 180,
            vertical: 180,
        },
    ];
    let bytes = encode(&ops, &tm_t88v()).unwrap();
    assert_eq!(
        bytes,
        [
            0x1B, 0x40, 0x1C, 0x2E, 0x1B, 0x52, 0x00, 0x1D, 0x50, 0xB4, 0xB4
        ]
    );
    assert_eq!(decode(&bytes, &tm_t88v()), ops);
}

#[test]
fn international_character_set_round_trips() {
    let ops = [Op::InternationalCharacterSet(15)];
    let bytes = encode(&ops, &tm_t88v()).unwrap();
    assert_eq!(bytes, [0x1B, b'R', 15]);
    assert_eq!(decode(&bytes, &tm_t88v()), ops);
}

#[test]
fn unknown_fs_commands_keep_their_parameters() {
    let print_mode = [0x1C, b'!', 0x00, b'o', b'k'];
    assert_eq!(
        decode(&print_mode, &tm_t88v()),
        [Op::Unknown(vec![0x1C, b'!', 0x00]), Op::Text("ok".into())]
    );

    let function = [0x1C, b'(', b'A', 2, 0, 0x30, 0x01];
    assert_eq!(
        decode(&function, &tm_t88v()),
        [Op::Unknown(function.to_vec())]
    );
}

#[test]
fn kanji_mode_commands() {
    assert_eq!(
        encode(&[Op::KanjiMode(true), Op::KanjiMode(false)], &tm_t88v()).unwrap(),
        [0x1C, b'&', 0x1C, b'.']
    );
    assert_eq!(
        decode(&[0x1C, b'&', 0x1C, b'.'], &tm_t88v()),
        [Op::KanjiMode(true), Op::KanjiMode(false)]
    );
}

#[test]
fn unknown_commands_are_kept_whole() {
    // GS ( L (graphics) is length-prefixed. ESC G (double strike) has one parameter.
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

#[test]
fn tear_off_through_the_protocol_dispatch_is_unsupported() {
    let profile = profile::by_id("TM-T88V").unwrap();
    match slipkit_core::protocol::encode(&[Op::TearOff], &profile) {
        Err(Error::Unsupported { reason, .. }) => assert_eq!(reason, "tear bar feed on TM-T88V"),
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

fn text() -> impl Strategy<Value = String> {
    // ASCII plus characters every page in `code_page` can print. Never empty:
    // empty text encodes to no bytes, so it cannot come back.
    proptest::string::string_regex("[ -~éèüñÅ£¥ßµ±°]{1,24}").unwrap()
}

/// TM-T88V slots holding CP437, CP850 and CP1252.
fn code_page() -> impl Strategy<Value = u8> {
    prop_oneof![Just(0u8), Just(2), Just(16)]
}

fn barcode() -> impl Strategy<Value = Op> {
    let kind = prop_oneof![
        Just(BarcodeKind::Upca),
        Just(BarcodeKind::Ean13),
        Just(BarcodeKind::Ean8),
        Just(BarcodeKind::Code39),
        Just(BarcodeKind::Itf),
        Just(BarcodeKind::Code128),
    ];
    (kind, text_ascii(), any::<u8>(), hri(), 2u8..=6).prop_map(
        |(kind, data, height, hri, module)| Op::Barcode {
            kind,
            data,
            height,
            hri,
            module,
        },
    )
}

/// Every operation the encoder emits. `Op::Unknown` is left out: its raw
/// bytes may parse as known commands, so it has no inverse.
fn op() -> impl Strategy<Value = Op> {
    let bitmap = (1u16..=8, 1u16..=16)
        .prop_flat_map(|(width_bytes, height)| {
            let len = usize::from(width_bytes) * usize::from(height);
            proptest::collection::vec(any::<u8>(), len)
                .prop_map(move |data| Bitmap::from_data(width_bytes * 8, height, data).unwrap())
        })
        .prop_map(Op::Raster);
    prop_oneof![
        Just(Op::Init),
        any::<bool>().prop_map(Op::KanjiMode),
        any::<u8>().prop_map(Op::InternationalCharacterSet),
        (any::<u8>(), any::<u8>()).prop_map(|(horizontal, vertical)| Op::MotionUnits {
            horizontal,
            vertical
        }),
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
        code_page().prop_map(Op::CodePage),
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
        barcode(),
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
