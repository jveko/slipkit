//! Direct decoding of StarPRNT command forms.
#![cfg(feature = "builtin-profiles")]

use proptest::prelude::*;
use slipkit_core::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
use slipkit_core::profile::{Profile, Protocol, by_id};
use slipkit_core::protocol::{Bitmap, Op, decode, starprnt::decode as star_decode};

fn tsp() -> Profile {
    by_id("TSP100IV").unwrap()
}

fn unknown(bytes: &[u8]) -> Op {
    Op::Unknown(bytes.to_vec())
}

#[test]
fn setup_commands_decode() {
    let p = tsp();
    assert_eq!(star_decode(&[0x1B, 0x40], &p), [Op::Init]);
    assert_eq!(
        star_decode(&[0x1B, 0x40, 0x1B, 0x7A, 0x01], &p),
        [Op::Init, Op::LineSpacing(32)]
    );
    assert_eq!(star_decode(&[0x1B, 0x7A, 0x00], &p), [Op::LineSpacing(24)]);
    assert_eq!(star_decode(&[0x1B, 0x7A, 0x30], &p), [Op::LineSpacing(24)]);
    assert_eq!(star_decode(&[0x1B, 0x7A, 0x31], &p), [Op::LineSpacing(32)]);
    assert_eq!(
        star_decode(&[0x1B, 0x7A, 0x02], &p),
        [unknown(&[0x1B, 0x7A, 0x02])]
    );
    assert_eq!(star_decode(&[0x1B, 0x30], &p), [Op::LineSpacing(24)]);
    assert_eq!(star_decode(&[0x1B, 0x71], &p), [Op::KanjiMode(false)]);
    assert_eq!(star_decode(&[0x1B, 0x70], &p), [Op::KanjiMode(true)]);
    assert_eq!(
        star_decode(&[0x1B, 0x71, 0x1B, 0x24, 0x00], &p),
        [Op::KanjiMode(false), Op::KanjiMode(false)]
    );
    assert_eq!(star_decode(&[0x1B, 0x24, 0x01], &p), [Op::KanjiMode(true)]);
    assert_eq!(star_decode(&[0x1B, 0x24, 0x31], &p), [Op::KanjiMode(true)]);
    assert_eq!(star_decode(&[0x1B, 0x24, 0x30], &p), [Op::KanjiMode(false)]);
    assert_eq!(
        star_decode(&[0x1B, 0x24, 0x02], &p),
        [unknown(&[0x1B, 0x24, 0x02])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x52, 0x00], &p),
        [Op::InternationalCharacterSet(0)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x52, 0xFF], &p),
        [Op::InternationalCharacterSet(255)]
    );
}

#[test]
fn print_style_commands_decode() {
    let p = tsp();
    assert_eq!(star_decode(&[0x1B, 0x45], &p), [Op::Bold(true)]);
    assert_eq!(star_decode(&[0x1B, 0x46], &p), [Op::Bold(false)]);
    assert_eq!(star_decode(&[0x1B, 0x2D, 0x00], &p), [Op::Underline(false)]);
    assert_eq!(star_decode(&[0x1B, 0x2D, 0x01], &p), [Op::Underline(true)]);
    assert_eq!(star_decode(&[0x1B, 0x2D, 0x30], &p), [Op::Underline(false)]);
    assert_eq!(star_decode(&[0x1B, 0x2D, 0x31], &p), [Op::Underline(true)]);
    assert_eq!(
        star_decode(&[0x1B, 0x2D, 0x02], &p),
        [unknown(&[0x1B, 0x2D, 0x02])]
    );
    assert_eq!(star_decode(&[0x1B, 0x34], &p), [Op::Invert(true)]);
    assert_eq!(star_decode(&[0x1B, 0x35], &p), [Op::Invert(false)]);
    assert_eq!(
        star_decode(&[0x1B, 0x69, 0x02, 0x01], &p),
        [Op::Size {
            width: 2,
            height: 3
        }]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x69, 0x31, 0x32], &p),
        [Op::Size {
            width: 3,
            height: 2
        }]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x69, 0x37, 0x37], &p),
        [Op::Size {
            width: 8,
            height: 8
        }]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x69, 0x38, 0x00], &p),
        [unknown(&[0x1B, 0x69, 0x38, 0x00])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x69, 0x08, 0x00], &p),
        [unknown(&[0x1B, 0x69, 0x08, 0x00])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1E, 0x46, 0x00], &p),
        [Op::Font(Font::A)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1E, 0x46, 0x01], &p),
        [Op::Font(Font::B)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1E, 0x46, 0x02], &p),
        [unknown(&[0x1B, 0x1E, 0x46, 0x02])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x61, 0x30], &p),
        [Op::Align(TextAlign::Left)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x61, 0x31], &p),
        [Op::Align(TextAlign::Center)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x61, 0x32], &p),
        [Op::Align(TextAlign::Right)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x61, 0x03], &p),
        [unknown(&[0x1B, 0x1D, 0x61, 0x03])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x74, 0x20], &p),
        [Op::CodePage(32)]
    );
}

#[test]
fn text_decodes_through_the_selected_page() {
    let p = tsp();
    assert_eq!(star_decode(&[0x82], &p), [Op::Text(String::from("é"))]);
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x74, 0x01, 0x82], &p),
        [Op::CodePage(1), Op::Text(String::from("é"))]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x74, 0x20, 0xFF], &p),
        [Op::CodePage(32), Op::Text(String::from("ÿ"))]
    );
    // Init returns the decoder to slot 0, whose page has no table, so 0xFF is a
    // no-break space in the CP437 fallback.
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x74, 0x20, 0x1B, 0x40, 0xFF], &p),
        [Op::CodePage(32), Op::Init, Op::Text(String::from("\u{a0}"))]
    );
    assert_eq!(star_decode(&[0x7E], &p), [Op::Text(String::from("~"))]);
    assert_eq!(
        star_decode(&[0x41, 0x42, 0x0A, 0x43], &p),
        [
            Op::Text(String::from("AB")),
            Op::LineFeed,
            Op::Text(String::from("C"))
        ]
    );
    assert_eq!(
        star_decode(&[0x41, 0x42], &p),
        [Op::Text(String::from("AB"))]
    );
}

#[test]
fn line_feeds_decode() {
    let p = tsp();
    assert_eq!(star_decode(&[0x0A], &p), [Op::LineFeed]);
    assert_eq!(star_decode(&[0x1B, 0x61, 0x03], &p), [Op::FeedLines(3)]);
    assert_eq!(
        star_decode(&[0x1B, 0x61, 0x00], &p),
        [unknown(&[0x1B, 0x61, 0x00])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x61, 0x80], &p),
        [unknown(&[0x1B, 0x61, 0x80])]
    );
    assert_eq!(star_decode(&[0x1B, 0x49, 0x0A], &p), [Op::FeedDots(10)]);
    assert_eq!(
        star_decode(&[0x1B, 0x49, 0x00], &p),
        [unknown(&[0x1B, 0x49, 0x00])]
    );
    assert_eq!(star_decode(&[0x1B, 0x49, 0xFF], &p), [Op::FeedDots(255)]);
}

#[test]
fn text_run_merges_and_unknown_bytes_merge() {
    let p = tsp();
    assert_eq!(
        star_decode(&[0x41, 0x42], &p),
        [Op::Text(String::from("AB"))]
    );
    assert_eq!(star_decode(&[0x00, 0x01], &p), [unknown(&[0x00, 0x01])]);
    assert_eq!(star_decode(&[0x7F, 0x7F], &p), [unknown(&[0x7F, 0x7F])]);
}

#[test]
fn text_merges_across_a_command_that_emits_nothing() {
    let p = tsp();
    // `ESC GS y S 1 1` sets the ECC level and emits no operation, so the text
    // on either side of it is one run.
    assert_eq!(
        star_decode(
            &[b'a', b'b', 0x1B, 0x1D, 0x79, 0x53, b'1', 0x01, b'c', b'd'],
            &p
        ),
        [Op::Text(String::from("abcd"))]
    );
}

#[test]
fn the_protocol_decoder_selects_by_profile() {
    let star = tsp();
    let bytes = slipkit_core::protocol::starprnt::encode(&[Op::Init], &star).unwrap();
    assert_eq!(decode(&bytes, &star), star_decode(&bytes, &star));
    let epson = by_id("TM-T88V").unwrap();
    let bytes = slipkit_core::protocol::escpos::encode(&[Op::Init], &epson).unwrap();
    assert_eq!(
        decode(&bytes, &epson),
        slipkit_core::protocol::escpos::decode(&bytes, &epson)
    );
    assert_eq!(Protocol::StarPrnt, star.protocol);
}

#[test]
fn dispatch_follows_the_profile_for_distinct_commands() {
    let epson = by_id("TM-T88V").unwrap();
    let bytes =
        slipkit_core::protocol::escpos::encode(&[Op::Align(TextAlign::Center)], &epson).unwrap();
    assert_eq!(decode(&bytes, &epson), [Op::Align(TextAlign::Center)]);
    let star = tsp();
    let bytes =
        slipkit_core::protocol::starprnt::encode(&[Op::Align(TextAlign::Center)], &star).unwrap();
    assert_eq!(decode(&bytes, &star), [Op::Align(TextAlign::Center)]);
}

#[test]
fn unlisted_and_incomplete_commands_keep_their_bytes() {
    let p = tsp();
    // An unlisted `ESC GS` function keeps three bytes and stops before the
    // following text.
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x51, 0x41], &p),
        [unknown(&[0x1B, 0x1D, 0x51]), Op::Text(String::from("A"))]
    );
    // Any other unlisted `ESC` command keeps two bytes.
    assert_eq!(
        star_decode(&[0x1B, 0x21, 0x41], &p),
        [unknown(&[0x1B, 0x21]), Op::Text(String::from("A"))]
    );
    // A stream that ends inside a command keeps every remaining byte.
    assert_eq!(star_decode(&[0x1B], &p), [unknown(&[0x1B])]);
    assert_eq!(star_decode(&[0x1B, 0x1D], &p), [unknown(&[0x1B, 0x1D])]);
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x61], &p),
        [unknown(&[0x1B, 0x1D, 0x61])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x69, 0x02], &p),
        [unknown(&[0x1B, 0x69, 0x02])]
    );
}

#[test]
fn invalid_parameters_keep_the_whole_command() {
    let p = tsp();
    // A printable parameter that a command rejects stays inside the unknown
    // command instead of starting a text run.
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x61, 0x41], &p),
        [unknown(&[0x1B, 0x1D, 0x61, 0x41])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x7A, 0x41], &p),
        [unknown(&[0x1B, 0x7A, 0x41])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x24, 0x41], &p),
        [unknown(&[0x1B, 0x24, 0x41])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x2D, 0x41], &p),
        [unknown(&[0x1B, 0x2D, 0x41])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x69, 0x39, 0x39], &p),
        [unknown(&[0x1B, 0x69, 0x39, 0x39])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1E, 0x46, 0x41], &p),
        [unknown(&[0x1B, 0x1E, 0x46, 0x41])]
    );
}

#[test]
fn text_runs_include_spaces_and_stop_at_the_command_length() {
    let p = tsp();
    assert_eq!(
        star_decode(&[0x41, 0x20, 0x42], &p),
        [Op::Text(String::from("A B"))]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x61, 0x30, 0x41], &p),
        [Op::Align(TextAlign::Left), Op::Text(String::from("A"))]
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn decode_never_panics(bytes in proptest::collection::vec(any::<u8>(), 0..256)) {
        for profile in slipkit_core::profile::builtin().unwrap() {
            if profile.protocol == Protocol::StarPrnt {
                let _ = star_decode(&bytes, profile);
            }
        }
    }
}

/// Decodes `command` followed by a text byte, so a window one byte off is visible.
fn unknown_then_text(command: &[u8]) {
    let p = tsp();
    let mut input = command.to_vec();
    input.push(b'Z');
    assert_eq!(
        star_decode(&input, &p),
        [unknown(command), Op::Text(String::from("Z"))],
        "{command:02X?}"
    );
}

#[test]
fn cuts_and_tear_off_decode() {
    let p = tsp();
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x00], &p),
        [Op::Cut(CutMode::Full)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x02], &p),
        [Op::Cut(CutMode::Full)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x30], &p),
        [Op::Cut(CutMode::Full)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x32], &p),
        [Op::Cut(CutMode::Full)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x01], &p),
        [Op::Cut(CutMode::Partial)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x03], &p),
        [Op::Cut(CutMode::Partial)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x31], &p),
        [Op::Cut(CutMode::Partial)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x33], &p),
        [Op::Cut(CutMode::Partial)]
    );
    assert_eq!(star_decode(&[0x1B, 0x64, 0x74], &p), [Op::TearOff]);
    assert_eq!(
        star_decode(&[0x1B, 0x64, 0x04], &p),
        [unknown(&[0x1B, 0x64, 0x04])]
    );
}

#[test]
fn drawer_decodes_from_its_parts() {
    let p = tsp();
    let timing = [0x1B, 0x07, 0x0A, 0x32];
    let mut pin_two = timing.to_vec();
    pin_two.push(0x07);
    assert_eq!(
        star_decode(&pin_two, &p),
        [Op::Drawer {
            pin: 2,
            on_ms: 100,
            off_ms: 500
        }]
    );
    let mut pin_five = timing.to_vec();
    pin_five.push(0x1A);
    assert_eq!(
        star_decode(&pin_five, &p),
        [Op::Drawer {
            pin: 5,
            on_ms: 100,
            off_ms: 500
        }]
    );
    assert_eq!(
        star_decode(&[0x07], &p),
        [Op::Drawer {
            pin: 2,
            on_ms: 200,
            off_ms: 200
        }]
    );
    assert_eq!(
        star_decode(&[0x1A], &p),
        [Op::Drawer {
            pin: 5,
            on_ms: 200,
            off_ms: 200
        }]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x07, 0x80, 0x20], &p),
        [unknown(&[0x1B, 0x07, 0x80, 0x20])]
    );
    let mut reinit = timing.to_vec();
    reinit.extend([0x1B, 0x40, 0x07]);
    assert_eq!(
        star_decode(&reinit, &p),
        [
            Op::Init,
            Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500
            }
        ]
    );
}

#[test]
fn a_zero_drawer_parameter_keeps_the_command() {
    let p = tsp();
    // `ESC BEL n1 n2` requires both pulses in 1 to 127. A zero pulse leaves
    // the four command bytes unknown, and the following `BEL` uses the
    // default pulse rather than a zero-width one.
    assert_eq!(
        star_decode(&[0x1B, 0x07, 0x00, 0x14, 0x07], &p),
        [
            unknown(&[0x1B, 0x07, 0x00, 0x14]),
            Op::Drawer {
                pin: 2,
                on_ms: 200,
                off_ms: 200
            }
        ]
    );
}

#[test]
fn unknown_commands_keep_their_stated_length() {
    // Three-byte fixed forms.
    for command in [
        &[0x1B, 0x2F, 0x41][..],
        &[0x1B, 0x25, 0x41][..],
        &[0x1B, 0x20, 0x41][..],
        &[0x1B, 0x6C, 0x41][..],
        &[0x1B, 0x51, 0x41][..],
        &[0x1B, 0x57, 0x41][..],
        &[0x1B, 0x68, 0x41][..],
        &[0x1B, 0x5F, 0x41][..],
        &[0x1B, 0x4A, 0x41][..],
        &[0x1B, 0x43, 0x41][..],
        &[0x1B, 0x4D, 0x43][..],
        &[0x1B, 0x4D, 0x44][..],
        &[0x1B, 0x4D, 0x45][..],
        &[0x1B, 0x4D, 0x46][..],
        &[0x1B, 0x4D, 0x47][..],
        &[0x1B, 0x4D, 0x4A][..],
    ] {
        unknown_then_text(command);
    }
    // Four-byte fixed forms.
    for command in [
        &[0x1B, 0x43, 0x00, 0x41][..],
        &[0x1B, 0x73, 0x41, 0x41][..],
        &[0x1B, 0x74, 0x41, 0x41][..],
        &[0x1B, 0x1E, 0x54, 0x41][..],
        &[0x1B, 0x1E, 0x61, 0x41][..],
        &[0x1B, 0x1E, 0x45, 0x41][..],
        &[0x1B, 0x1E, 0x41, 0x41][..],
        &[0x1B, 0x1E, 0x64, 0x41][..],
        &[0x1B, 0x1E, 0x72, 0x41][..],
        &[0x1B, 0x1E, 0x52, 0x41][..],
        &[0x1B, 0x1E, 0x63, 0x41][..],
        &[0x1B, 0x1E, 0x43, 0x41][..],
        &[0x1B, 0x1E, 0x42, 0x41][..],
        &[0x1B, 0x1D, 0x62, 0x41][..],
        &[0x1B, 0x1D, 0x42, 0x31][..],
        &[0x1B, 0x1D, 0x42, 0x32][..],
        &[0x1B, 0x1D, 0x42, 0x33][..],
        &[0x1B, 0x1D, 0x42, 0x42][..],
        &[0x1B, 0x1D, 0x42, 0x43][..],
        &[0x1B, 0x3F, 0x0A, 0x00][..],
        &[0x1B, 0x16, 0x13, 0x41][..],
        &[0x1B, 0x16, 0x14, 0x41][..],
    ] {
        unknown_then_text(command);
    }
    // Five-byte fixed forms.
    for command in [
        &[0x1B, 0x23, 0x2A, 0x0A, 0x00][..],
        &[0x1B, 0x1D, 0x41, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x52, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x63, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x19, 0x14, 0x41][..],
    ] {
        unknown_then_text(command);
    }
    // Six-byte fixed forms.
    for command in [
        &[0x1B, 0x1D, 0x6D, 0x41, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x03, 0x41, 0x41, 0x41][..],
    ] {
        unknown_then_text(command);
    }
    // Seven-byte fixed forms.
    for command in [
        &[0x1B, 0x1D, 0x68, 0x30, 0x41, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x19, 0x11, 0x41, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x19, 0x12, 0x41, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x19, 0x13, 0x41, 0x41, 0x41][..],
    ] {
        unknown_then_text(command);
    }
    // Counted forms.
    // `ESC GS J` with the manual's `fn d1 d2`: pL = 3, so the command is
    // 5 + 3 = 8 bytes (2.3.20:5680).
    unknown_then_text(&[0x1B, 0x1D, 0x4A, 0x03, 0x00, 0x30, 0x00, 0x00]);
    unknown_then_text(&[0x1B, 0x1D, 0x28, 0x4C, 0x02, 0x00, 0x41, 0x41]);
    unknown_then_text(&[0x1B, 0x1D, 0x29, 0x45, 0x02, 0x00, 0x41, 0x41]);
    // `ESC GS ) SP` with the manual's `fn id1 id2`: p1 = 3, so the command is
    // 8 + 3 = 11 bytes (2.3.33:9356).
    unknown_then_text(&[
        0x1B, 0x1D, 0x29, 0x20, 0x03, 0x00, 0x00, 0x00, 0x31, 0x01, 0x00,
    ]);
    unknown_then_text(&[0x1B, 0x1D, 0x38, 0x4C, 0x02, 0x00, 0x00, 0x00, 0x41, 0x41]);
    unknown_then_text(&[0x1B, 0x1D, 0x42, 0x30, 0x02, 0x00, 0x41, 0x41]);
    unknown_then_text(&[0x1B, 0x1D, 0x42, 0x40, 0x02, 0x00, 0x41, 0x41]);
    unknown_then_text(&[
        0x1B, 0x1D, 0x73, 0x52, 0x01, 0x00, 0x02, 0x00, 0x00, 0x41, 0x41,
    ]);
    unknown_then_text(&[0x1B, 0x4B, 0x02, 0x00, 0x41, 0x41]);
    unknown_then_text(&[0x1B, 0x4C, 0x02, 0x00, 0x41, 0x41]);
    unknown_then_text(&[0x1B, 0x58, 0x02, 0x00, 0x41, 0x41, 0x41, 0x41, 0x41, 0x41]);
    let mut k = vec![0x1B, 0x6B, 0x02, 0x00];
    k.extend([0x41u8; 48]);
    unknown_then_text(&k);
    // PDF417.
    unknown_then_text(&[0x1B, 0x1D, 0x78, 0x53, 0x30, 0x00, 0x41, 0x42]);
    unknown_then_text(&[0x1B, 0x1D, 0x78, 0x53, 0x31, 0x41]);
    unknown_then_text(&[0x1B, 0x1D, 0x78, 0x44, 0x02, 0x00, 0x41, 0x41]);
    unknown_then_text(&[0x1B, 0x1D, 0x78, 0x50]);
    // Page mode.
    for command in [
        &[0x1B, 0x1D, 0x50, 0x30][..],
        &[0x1B, 0x1D, 0x50, 0x31][..],
        &[0x1B, 0x1D, 0x50, 0x32, 0x41][..],
        &[
            0x1B, 0x1D, 0x50, 0x33, 0x41, 0x41, 0x41, 0x41, 0x41, 0x41, 0x41, 0x41,
        ][..],
        &[0x1B, 0x1D, 0x50, 0x34, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x50, 0x35, 0x41, 0x41][..],
        &[0x1B, 0x1D, 0x50, 0x36][..],
        &[0x1B, 0x1D, 0x50, 0x37][..],
        &[0x1B, 0x1D, 0x50, 0x38][..],
    ] {
        unknown_then_text(command);
    }
    // ESC D through the first NUL.
    unknown_then_text(&[0x1B, 0x44, 0x41, 0x42, 0x00]);
    // ESC # * LF NUL.
    unknown_then_text(&[0x1B, 0x23, 0x2A, 0x0A, 0x00]);
    // ESC r registers 72 glyph bytes.
    let mut register = vec![0x1B, 0x72, 0x4D, 0x21];
    register.extend([0x41u8; 72]);
    unknown_then_text(&register);
    // ESC GS # m N n1..n4 LF NUL.
    unknown_then_text(&[
        0x1B, 0x1D, 0x23, 0x57, 0x55, 0x30, 0x30, 0x30, 0x30, 0x0A, 0x00,
    ]);
}

#[test]
fn esc_amp_register_and_delete_forms() {
    let p = tsp();
    let mut register = vec![0x1B, 0x26, 0x31, 0x31, 0x20];
    register.extend([0x41u8; 48]);
    let mut input = register.clone();
    input.push(b'Z');
    assert_eq!(
        star_decode(&input, &p),
        [unknown(&register), Op::Text(String::from("Z"))]
    );
    unknown_then_text(&[0x1B, 0x26, 0x31, 0x30, 0x20]);
}

#[test]
fn unknown_commands_keep_only_their_prefix() {
    let p = tsp();
    assert_eq!(
        star_decode(&[0x1D, 0x42, 0x5A], &p),
        [unknown(&[0x1D]), Op::Text(String::from("BZ"))]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x51, 0x5A], &p),
        [unknown(&[0x1B, 0x1D, 0x51]), Op::Text(String::from("Z"))]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x21, 0x41], &p),
        [unknown(&[0x1B, 0x21]), Op::Text(String::from("A"))]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1E, 0x6D], &p),
        [unknown(&[0x1B, 0x1E, 0x6D])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x42, 0x39, 0x5A], &p),
        [
            unknown(&[0x1B, 0x1D, 0x42, 0x39]),
            Op::Text(String::from("Z"))
        ]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x38, 0x30, 0x5A], &p),
        [
            unknown(&[0x1B, 0x1D, 0x38, 0x30]),
            Op::Text(String::from("Z"))
        ]
    );
    assert_eq!(star_decode(&[0x1C], &p), [unknown(&[0x1C])]);
    assert_eq!(star_decode(&[0x1E], &p), [unknown(&[0x1E])]);
}

#[test]
fn a_trailing_command_is_unknown() {
    let p = tsp();
    assert_eq!(star_decode(&[0x1B], &p), [unknown(&[0x1B])]);
    assert_eq!(star_decode(&[0x1B, 0x1D], &p), [unknown(&[0x1B, 0x1D])]);
    assert_eq!(star_decode(&[0x1B, 0x49], &p), [unknown(&[0x1B, 0x49])]);
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x74], &p),
        [unknown(&[0x1B, 0x1D, 0x74])]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x44, 0x41], &p),
        [unknown(&[0x1B, 0x44, 0x41])]
    );
}

#[test]
fn binary_parameter_bytes_are_not_aliases() {
    let p = tsp();
    // Page mode's counted forms are the ASCII digits only, and `ESC GS B`
    // counts only after an ASCII zero; `ESC RS F` reads only the binary 0
    // and 1 as Font A and B. The binary bytes keep the family's
    // unlisted-subcommand window, so the next byte decodes on its own.
    for command in [
        &[0x1B, 0x1D, 0x50, 0x02][..],
        &[0x1B, 0x1D, 0x50, 0x03][..],
        &[0x1B, 0x1D, 0x50, 0x04][..],
        &[0x1B, 0x1D, 0x50, 0x05][..],
        &[0x1B, 0x1D, 0x42, 0x00][..],
        &[0x1B, 0x1E, 0x46, 0x30][..],
        &[0x1B, 0x1E, 0x46, 0x31][..],
    ] {
        let mut input = command.to_vec();
        input.push(b'Z');
        assert_eq!(
            star_decode(&input, &p),
            [unknown(command), Op::Text(String::from("Z"))],
            "{command:02X?}"
        );
    }
}

#[test]
fn guard_fallbacks_keep_their_windows() {
    let p = tsp();
    // The register form accepts the binary one as well as the ASCII digit.
    let mut register = vec![0x1B, 0x26, 0x31, 0x01, 0x20];
    register.extend([0x41u8; 48]);
    unknown_then_text(&register);
    // A zero off-time is outside the drawer pulse range.
    unknown_then_text(&[0x1B, 0x07, 0x0A, 0x00]);
    // A byte other than DC3 or DC4 after SYN is an unlisted two-byte command.
    assert_eq!(
        star_decode(&[0x1B, 0x16, 0x41, 0x41], &p),
        [unknown(&[0x1B, 0x16]), Op::Text(String::from("AA"))]
    );
    // PDF417 `S 2` and `S 3` share the six-byte window.
    unknown_then_text(&[0x1B, 0x1D, 0x78, 0x53, 0x32, 0x41]);
    unknown_then_text(&[0x1B, 0x1D, 0x78, 0x53, 0x33, 0x41]);
    // An unlisted parameter of the `M` and `#` families keeps two bytes.
    assert_eq!(
        star_decode(&[0x1B, 0x4D, 0x41], &p),
        [unknown(&[0x1B, 0x4D]), Op::Text(String::from("A"))]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x23, 0x41], &p),
        [unknown(&[0x1B, 0x23]), Op::Text(String::from("A"))]
    );
    // An unlisted subcommand of the QR family keeps four bytes.
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x79, 0x5A, 0x41], &p),
        [
            unknown(&[0x1B, 0x1D, 0x79, 0x5A]),
            Op::Text(String::from("A"))
        ]
    );
    // `ESC GS s` with a subcommand other than `R` keeps the three-byte
    // unlisted-function window instead of reading a 24-bit count.
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x1D, 0x73, 0x41, 0x01, 0x00, 0x02, 0x00, 0x00, 0x41, 0x41
            ],
            &p
        ),
        [
            unknown(&[0x1B, 0x1D, 0x73]),
            Op::Text(String::from("A")),
            unknown(&[0x01, 0x00, 0x02, 0x00, 0x00]),
            Op::Text(String::from("AA")),
        ]
    );
    // PDF417 `S` with a parameter outside `0`..`3` keeps four bytes.
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x78, 0x53, 0x39, 0x41], &p),
        [
            unknown(&[0x1B, 0x1D, 0x78, 0x53]),
            Op::Text(String::from("9A"))
        ]
    );
}

#[test]
fn huge_stated_lengths_do_not_wrap_after_a_bad_count() {
    let p = tsp();
    // The trailing text byte makes a wrapped 32-bit total visible.
    let huge = [0x1B, 0x1D, 0x38, 0x4C, 0xFF, 0xFF, 0xFF, 0xFF, 0x30, 0x5A];
    assert_eq!(star_decode(&huge, &p), [unknown(&huge)]);
    let p4_only = [0x1B, 0x1D, 0x38, 0x4C, 0x00, 0x00, 0x00, 0xFF, 0x30, 0x5A];
    assert_eq!(star_decode(&p4_only, &p), [unknown(&p4_only)]);
    let wide = [0x1B, 0x4B, 0xFF, 0xFF];
    assert_eq!(star_decode(&wide, &p), [unknown(&wide)]);
    let list = [0x1B, 0x4C, 0xFF, 0xFF];
    assert_eq!(star_decode(&list, &p), [unknown(&list)]);
    let fine = [0x1B, 0x6B, 0xFF, 0xFF];
    assert_eq!(star_decode(&fine, &p), [unknown(&fine)]);
    let column = [0x1B, 0x58, 0xFF, 0xFF];
    assert_eq!(star_decode(&column, &p), [unknown(&column)]);
    let reader = [0x1B, 0x1D, 0x42, 0x30, 0xFF, 0xFF, 0x41];
    assert_eq!(star_decode(&reader, &p), [unknown(&reader)]);
    let paren = [0x1B, 0x1D, 0x28, 0x4C, 0xFF, 0xFF, 0x41];
    assert_eq!(star_decode(&paren, &p), [unknown(&paren)]);
    let close = [0x1B, 0x1D, 0x29, 0x45, 0xFF, 0xFF, 0x41];
    assert_eq!(star_decode(&close, &p), [unknown(&close)]);
}

#[test]
fn raster_image_decodes() {
    let p = tsp();
    let bitmap = Bitmap::from_data(16, 1, vec![0xFF, 0x01]).unwrap();
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x1D, 0x53, 0x01, 0x02, 0x00, 0x01, 0x00, 0x00, 0xFF, 0x01
            ],
            &p
        ),
        [Op::Raster(bitmap)]
    );
    // A zero width or height keeps the eight-byte header; the color byte
    // that follows merges with it as unknown.
    for command in [
        &[0x1B, 0x1D, 0x53, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00][..],
        &[0x1B, 0x1D, 0x53, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00][..],
    ] {
        assert_eq!(
            star_decode(command, &p),
            [unknown(command)],
            "{command:02X?}"
        );
    }
    let short = [0x1B, 0x1D, 0x53, 0x01, 0x02, 0x00, 0x02, 0x00, 0x00, 0xFF];
    assert_eq!(star_decode(&short, &p), [unknown(&short)]);
}

#[test]
fn compressed_raster_image_decodes() {
    let p = tsp();
    let raw = manual_raw();
    let bitmap = Bitmap::from_data(64, 4, raw).unwrap();
    assert_eq!(
        star_decode(
            &[manual_compressed_header(), manual_compressed_stream()].concat(),
            &p
        ),
        [Op::Raster(bitmap)]
    );
    let run = [
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x07, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0xFA, 0x00,
    ];
    assert_eq!(
        star_decode(&run, &p),
        [Op::Raster(Bitmap::from_data(8, 7, vec![0; 7]).unwrap())]
    );
    let noop = [
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00,
        0xAA,
    ];
    assert_eq!(
        star_decode(&noop, &p),
        [Op::Raster(Bitmap::from_data(8, 1, vec![0xAA]).unwrap())]
    );
    for command in [
        &[
            0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x02, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
        ][..],
        &[
            0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x21, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
        ][..],
        &[
            0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01,
            0x41, 0x42,
        ][..],
        &[
            0x1B, 0x1D, 0x58, 0x02, 0x01, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x41,
        ][..],
        &[
            0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00,
            0x41,
        ][..],
    ] {
        assert_eq!(
            star_decode(command, &p),
            [unknown(command)],
            "{command:02X?}"
        );
    }
    let bad_count = [
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x41,
    ];
    assert_eq!(star_decode(&bad_count, &p), [unknown(&bad_count)]);
    // An over-expanding run followed by the other header form: the first run
    // is refused before the second run's guard subtracts from `expected`.
    let mut over = vec![
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00,
    ];
    over.extend([0x81, 0x00, 0x00, 0x41]);
    assert_eq!(star_decode(&over, &p), [unknown(&over)]);
    let mut over_literal = vec![
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x05, 0x00, 0x00, 0x00, 0x00,
    ];
    over_literal.extend([0x01, 0x41, 0x42, 0x81, 0x00]);
    assert_eq!(star_decode(&over_literal, &p), [unknown(&over_literal)]);
}

#[test]
fn a_packbits_stream_that_expands_short_is_refused() {
    let p = tsp();
    // Two row bytes expect exactly two bytes back. The stream holds one
    // complete literal run (`00` copies `FF`), one byte short of the two
    // expected, so it is unknown over the whole stated length instead of
    // being padded to the expected size.
    let short = [
        0x1B, 0x1D, 0x58, 0x01, 0x02, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF,
    ];
    assert_eq!(star_decode(&short, &p), [unknown(&short)]);
}

fn manual_raw() -> Vec<u8> {
    vec![
        0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x80, 0x00, 0x08, 0x00, 0x00, 0x80, 0x00, 0x08,
        0x00, 0x00, 0x80, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        0xFF, 0xFF,
    ]
}

fn manual_compressed_header() -> Vec<u8> {
    vec![
        0x1B, 0x1D, 0x58, 0x01, 0x08, 0x00, 0x04, 0x00, 0x16, 0x00, 0x00, 0x00, 0x00,
    ]
}

fn manual_compressed_stream() -> Vec<u8> {
    vec![
        0xFD, 0x00, 0x00, 0x08, 0xFF, 0x00, 0x02, 0x80, 0x00, 0x08, 0xFF, 0x00, 0x02, 0x80, 0x00,
        0x08, 0xFF, 0x00, 0x00, 0x80, 0xF3, 0xFF,
    ]
}

#[test]
fn huge_stated_lengths_do_not_wrap_in_raster_commands() {
    let p = tsp();
    let header = [0x1B, 0x1D, 0x53, 0x01, 0x80, 0x00, 0xFF, 0xFF, 0x00];
    assert_eq!(star_decode(&header, &p), [unknown(&header)]);
}

#[test]
fn raster_images_accept_their_limits() {
    let p = tsp();
    // The widest accepted row is 128 bytes.
    let mut wide = vec![0x1B, 0x1D, 0x53, 0x01, 0x80, 0x00, 0x01, 0x00, 0x00];
    wide.extend([0x41u8; 128]);
    assert_eq!(
        star_decode(&wide, &p),
        [Op::Raster(
            Bitmap::from_data(1024, 1, vec![0x41; 128]).unwrap()
        )]
    );
    // The tallest accepted image is 65535 rows of one byte.
    let mut tall = vec![0x1B, 0x1D, 0x53, 0x01, 0x01, 0x00, 0xFF, 0xFF, 0x00];
    tall.extend([0x41u8; 65535]);
    assert_eq!(
        star_decode(&tall, &p),
        [Op::Raster(
            Bitmap::from_data(8, 65535, vec![0x41; 65535]).unwrap()
        )]
    );
}

#[test]
fn compressed_raster_images_accept_their_limits() {
    let p = tsp();
    // The widest accepted row is 128 bytes, one 128-byte repeat run.
    let wide = [
        0x1B, 0x1D, 0x58, 0x01, 0x80, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x81, 0x00,
    ];
    assert_eq!(
        star_decode(&wide, &p),
        [Op::Raster(
            Bitmap::from_data(1024, 1, vec![0; 128]).unwrap()
        )]
    );
    // The tallest accepted image is 800 rows: six 128-byte runs and a 32-byte
    // run.
    let mut tall = vec![
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x20, 0x03, 0x0E, 0x00, 0x00, 0x00, 0x00,
    ];
    for _ in 0..6 {
        tall.extend([0x81, 0x00]);
    }
    tall.extend([0xE1, 0x00]);
    assert_eq!(
        star_decode(&tall, &p),
        [Op::Raster(Bitmap::from_data(8, 800, vec![0; 800]).unwrap())]
    );
}

#[test]
fn refused_raster_commands_keep_their_windows() {
    let p = tsp();
    // Raw images: an invalid module ends the command after `ESC GS S m`, and
    // an invalid width or height ends it after `yH` (2.3.12:2916).
    let module = [0x1B, 0x1D, 0x53, 0x02, b'A', b'Z'];
    assert_eq!(
        star_decode(&module, &p),
        [unknown(&module[..4]), Op::Text(String::from("AZ"))]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x53, 0x02], &p),
        [unknown(&[0x1B, 0x1D, 0x53, 0x02])]
    );
    for header in [
        &[0x1B, 0x1D, 0x53, 0x01, 0x00, 0x00, 0x41, 0x42][..],
        &[0x1B, 0x1D, 0x53, 0x01, 0x01, 0x00, 0x00, 0x00][..],
        &[0x1B, 0x1D, 0x53, 0x01, 0x81, 0x00, 0x01, 0x00][..],
    ] {
        let bytes = [header, b"CZ"].concat();
        assert_eq!(
            star_decode(&bytes, &p),
            [unknown(header), Op::Text(String::from("CZ"))],
            "{header:02X?}"
        );
    }
    // A wrong color keeps the whole stated length once its row is present.
    unknown_then_text(&[0x1B, 0x1D, 0x53, 0x01, 0x01, 0x00, 0x01, 0x00, 0x01, 0x41]);
    // Compressed images: a wrong module, a zero width, a zero height, 801
    // rows, a wrong color and a repeat header without its byte.
    unknown_then_text(&[
        0x1B, 0x1D, 0x58, 0x02, 0x01, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x41,
    ]);
    unknown_then_text(&[
        0x1B, 0x1D, 0x58, 0x01, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x80,
    ]);
    unknown_then_text(&[
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x80,
    ]);
    unknown_then_text(&[
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x21, 0x03, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00,
    ]);
    unknown_then_text(&[
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x41,
    ]);
    unknown_then_text(&[
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0xFF,
    ]);
    // 801 rows with a stream that decompresses: six 128-byte runs and a
    // 33-byte run.
    let mut tall = vec![
        0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x21, 0x03, 0x0E, 0x00, 0x00, 0x00, 0x00,
    ];
    for _ in 0..6 {
        tall.extend([0x81, 0x00]);
    }
    tall.extend([0xE0, 0x00]);
    unknown_then_text(&tall);
    // A width of 129 bytes is refused only once its whole stream is present:
    // a 128-byte run and a one-byte literal.
    unknown_then_text(&[
        0x1B, 0x1D, 0x58, 0x01, 0x81, 0x00, 0x01, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x81, 0x00,
        0x00, 0x41,
    ]);
}

#[test]
fn trailing_raster_headers_are_unknown() {
    let p = tsp();
    // A stream that ends inside a raster header keeps every remaining byte.
    let raw_width = [0x1B, 0x1D, 0x53, 0x01, 0x02, 0x41];
    assert_eq!(star_decode(&raw_width, &p), [unknown(&raw_width)]);
    let raw_color = [0x1B, 0x1D, 0x53, 0x01, 0x01, 0x00, 0x01, 0x41];
    assert_eq!(star_decode(&raw_color, &p), [unknown(&raw_color)]);
    let compressed = [0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x41];
    assert_eq!(star_decode(&compressed, &p), [unknown(&compressed)]);
    let compressed_count = [0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x01, 0x00, 0x41];
    assert_eq!(
        star_decode(&compressed_count, &p),
        [unknown(&compressed_count)]
    );
}

#[test]
fn qr_decodes_from_its_five_commands() {
    let p = tsp();
    let bytes = [
        0x1B, 0x1D, 0x79, 0x53, 0x30, 0x02, 0x1B, 0x1D, 0x79, 0x53, 0x31, 0x01, 0x1B, 0x1D, 0x79,
        0x53, 0x32, 0x06, 0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x02, 0x00, 0x41, 0x42, 0x1B,
        0x1D, 0x79, 0x50,
    ];
    assert_eq!(
        star_decode(&bytes, &p),
        [Op::Qr {
            data: String::from("AB"),
            module: 6,
            ecc: Ecc::M
        }]
    );
}

#[test]
fn qr_settings_and_payload_forms_decode() {
    let p = tsp();
    let model_one = [
        0x1B, 0x1D, 0x79, 0x53, 0x30, 0x01, 0x1B, 0x1D, 0x79, 0x53, 0x32, 0x04, 0x1B, 0x1D, 0x79,
        0x44, 0x31, 0x00, 0x03, 0x00, 0x41, 0x42, 0x43, 0x1B, 0x1D, 0x79, 0x50,
    ];
    assert_eq!(
        star_decode(&model_one, &p),
        [Op::Qr {
            data: String::from("ABC"),
            module: 4,
            ecc: Ecc::L
        }]
    );
    let two_blocks = [
        0x1B, 0x1D, 0x79, 0x44, 0x32, 0x02, 0x01, 0x01, 0x00, 0x37, 0x02, 0x02, 0x00, 0x41, 0x42,
        0x1B, 0x1D, 0x79, 0x50,
    ];
    assert_eq!(
        star_decode(&two_blocks, &p),
        [Op::Qr {
            data: String::from("7AB"),
            module: 3,
            ecc: Ecc::L
        }]
    );
    for (level, ecc) in [(2u8, Ecc::Q), (3, Ecc::H)] {
        let bytes = [
            &[0x1B, 0x1D, 0x79, 0x53, 0x31, level][..],
            &[0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x01, 0x00, 0x41][..],
            &[0x1B, 0x1D, 0x79, 0x50][..],
        ]
        .concat();
        assert_eq!(
            star_decode(&bytes, &p),
            [Op::Qr {
                data: String::from("A"),
                module: 3,
                ecc
            }]
        );
    }
    let twice = [
        0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x01, 0x00, 0x41, 0x1B, 0x1D, 0x79, 0x50, 0x1B,
        0x1D, 0x79, 0x50,
    ];
    assert_eq!(
        star_decode(&twice, &p),
        [
            Op::Qr {
                data: String::from("A"),
                module: 3,
                ecc: Ecc::L
            },
            Op::Qr {
                data: String::from("A"),
                module: 3,
                ecc: Ecc::L
            }
        ]
    );
    for command in [
        &[0x1B, 0x1D, 0x79, 0x50][..],
        &[0x1B, 0x1D, 0x79, 0x53, 0x30, 0x00][..],
        &[0x1B, 0x1D, 0x79, 0x53, 0x32, 0x0D][..],
        &[0x1B, 0x1D, 0x79, 0x53, 0x31, 0x04][..],
    ] {
        assert_eq!(
            star_decode(command, &p),
            [unknown(command)],
            "{command:02X?}"
        );
    }
    unknown_then_text(&[
        0x1B, 0x1D, 0x79, 0x44, 0x31, 0x01, 0x03, 0x00, 0x41, 0x42, 0x43,
    ]);
    // A payload set up before Init is gone; the print has nothing to print.
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x01, 0x00, 0x41, 0x1B, 0x40, 0x1B, 0x1D,
                0x79, 0x50
            ],
            &p
        ),
        [Op::Init, unknown(&[0x1B, 0x1D, 0x79, 0x50])]
    );
    // A Kanji block keeps the whole command unknown.
    unknown_then_text(&[0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x04, 0x01, 0x00, 0x41]);
}

#[test]
fn qr_binary_payloads_read_with_replacement_characters() {
    let p = tsp();
    let bytes = [
        0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x02, 0x00, 0xFF, 0xFE, 0x1B, 0x1D, 0x79, 0x50,
    ];
    assert_eq!(
        star_decode(&bytes, &p),
        [Op::Qr {
            data: String::from("\u{FFFD}\u{FFFD}"),
            module: 3,
            ecc: Ecc::L
        }]
    );
}

#[test]
fn huge_qr_lengths_do_not_wrap() {
    let p = tsp();
    let huge = [0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xFF, 0xFF];
    assert_eq!(star_decode(&huge, &p), [unknown(&huge)]);
    let over = [0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0xC1, 0x1B];
    assert_eq!(star_decode(&over, &p), [unknown(&over)]);
    let short_block = [0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0xB1, 0x1B, 0x41];
    assert_eq!(
        star_decode(&short_block, &p),
        [unknown(&short_block[..9]), Op::Text(String::from("A"))]
    );
}

#[test]
fn qr_block_errors_stop_at_the_offending_header() {
    let p = tsp();
    // A zero block count ends the command after `ESC GS y D 2 a`.
    let no_blocks = [0x1B, 0x1D, 0x79, 0x44, 0x32, 0x00, b'A', b'Z'];
    assert_eq!(
        star_decode(&no_blocks, &p),
        [unknown(&no_blocks[..6]), Op::Text(String::from("AZ"))]
    );
    // A block type outside 1 to 4 ends it after `m nL nH`.
    let bad_kind = [
        0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x05, 0x01, 0x00, b'A', b'Z',
    ];
    assert_eq!(
        star_decode(&bad_kind, &p),
        [unknown(&bad_kind[..9]), Op::Text(String::from("AZ"))]
    );
    // A block byte count of zero ends it there too.
    let empty_block = [
        0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x00, 0x00, b'A', b'Z',
    ];
    assert_eq!(
        star_decode(&empty_block, &p),
        [unknown(&empty_block[..9]), Op::Text(String::from("AZ"))]
    );
    // A block byte count above 7,089 ends it there too.
    let over_block = [
        0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0xB2, 0x1B, b'A', b'Z',
    ];
    assert_eq!(
        star_decode(&over_block, &p),
        [unknown(&over_block[..9]), Op::Text(String::from("AZ"))]
    );
    // A block whose data is cut short ends at its header as well.
    let cut = [0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x02, 0x00, b'A'];
    assert_eq!(
        star_decode(&cut, &p),
        [unknown(&cut[..9]), Op::Text(String::from("A"))]
    );
}

#[test]
fn refused_qr_data_clears_the_stored_payload() {
    let p = tsp();
    // A refused D 1 with a bad data type clears the payload stored before it.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0x01, 0x00, b'A'];
    bytes.extend([0x1B, 0x1D, 0x79, 0x44, 0x31, 0x01, 0x01, 0x00, b'B']);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    assert_eq!(star_decode(&bytes, &p), [unknown(&bytes[9..])]);
    // A Kanji D 2 block clears it too.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0x01, 0x00, b'A'];
    bytes.extend([0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x04, 0x01, 0x00, b'B']);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    assert_eq!(star_decode(&bytes, &p), [unknown(&bytes[9..])]);
    // A D 2 whose blocks together exceed 7,089 bytes clears it as well.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0x01, 0x00, b'A'];
    bytes.extend([0x1B, 0x1D, 0x79, 0x44, 0x32, 0x02, 0x01, 0xB1, 0x1B]);
    bytes.extend(vec![b'C'; 7089]);
    bytes.extend([0x01, 0x01, 0x00, b'D']);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    assert_eq!(star_decode(&bytes, &p), [unknown(&bytes[9..])]);
}

#[test]
fn qr_prints_do_not_reconvert_the_payload() {
    use std::time::{Duration, Instant};

    let p = tsp();
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xB1, 0x1B];
    bytes.extend(vec![b'A'; 7089]);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50].repeat(4000));
    let start = Instant::now();
    let ops = star_decode(&bytes, &p);
    let elapsed = start.elapsed();
    // The payload is decoded to text once when it is stored. A print clones
    // at most 7,089 bytes and compares that length with the budget, so 4,000
    // prints are 147 clones (the budget allows 147) and 3,853 constant
    // refusals: about a megabyte of copying in all. The 2 s bound is over two
    // orders of magnitude above a megabyte of memory copies on any target
    // that runs this suite, and the work depends on neither load nor I/O, so
    // the test cannot flake. It fails only if a print starts converting or
    // scanning the payload, or walking the operations emitted before it.
    assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    assert_eq!(
        ops.iter().filter(|op| matches!(op, Op::Qr { .. })).count(),
        147
    );
}

#[test]
fn qr_payload_output_is_bounded() {
    let p = tsp();
    let payload = vec![b'A'; 7089];
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0xB1, 0x1B];
    bytes.extend(&payload);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50].repeat(148));
    let ops = star_decode(&bytes, &p);
    let emitted: usize = ops
        .iter()
        .filter_map(|op| match op {
            Op::Qr { data, .. } => Some(data.len()),
            _ => None,
        })
        .sum();
    assert_eq!(
        ops.iter().filter(|op| matches!(op, Op::Qr { .. })).count(),
        147
    );
    assert!(emitted <= 1_048_576);
    let unprinted: usize = ops
        .iter()
        .filter_map(|op| match op {
            Op::Unknown(bytes) => Some(bytes.len()),
            _ => None,
        })
        .sum();
    assert_eq!(unprinted, 4);
}

#[test]
fn barcodes_decode_each_symbology() {
    let p = tsp();
    let barcode = |kind: BarcodeKind, data: &str, height: u8, hri: Hri, module: u8| Op::Barcode {
        kind,
        data: String::from(data),
        height,
        hri,
        module,
    };
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x06, 0x02, 0x02, 0x50, 0x25, 0x37, 0x41, 0x25, 0x30, 0x31, 0x1E
            ],
            &p
        ),
        [barcode(BarcodeKind::Code128, "A%1", 80, Hri::Below, 3)]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x06, 0x02, 0x02, 0x50, 0x25, 0x38, b'1', b'2', b'3', b'4', b'5', b'6',
                0x1E
            ],
            &p
        ),
        [barcode(BarcodeKind::Code128, "123456", 80, Hri::Below, 3)]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x06, 0x02, 0x02, 0x50, b'A', b'%', b'0', b'B', 0x1E
            ],
            &p
        ),
        [barcode(BarcodeKind::Code128, "A%B", 80, Hri::Below, 3)]
    );
    assert_eq!(
        star_decode(&[0x1B, 0x62, 0x06, 0x02, 0x02, 0x50, b'A', 0x1E], &p),
        [barcode(BarcodeKind::Code128, "A", 80, Hri::Below, 3)]
    );
    // The ASCII aliases of the symbology and parameter bytes.
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x33, 0x32, 0x32, 0x50, b'5', b'9', b'0', b'1', b'2', b'3', b'4', b'1',
                b'2', b'3', b'4', b'5', 0x1E
            ],
            &p
        ),
        [barcode(
            BarcodeKind::Ean13,
            "590123412345",
            80,
            Hri::Below,
            3
        )]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x05, 0x32, 0x37, 0x50, b'1', b'2', b'3', b'4', 0x1E
            ],
            &p
        ),
        [barcode(BarcodeKind::Itf, "1234", 80, Hri::Below, 2)]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x01, 0x01, 0x02, 0x50, b'0', b'3', b'6', b'0', b'0', b'0', b'2', b'9',
                b'1', b'4', b'5', 0x1E
            ],
            &p
        ),
        [barcode(BarcodeKind::Upca, "03600029145", 80, Hri::None, 3)]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x02, 0x02, 0x02, 0x50, b'9', b'6', b'3', b'8', b'5', b'0', b'7', 0x1E
            ],
            &p
        ),
        [barcode(BarcodeKind::Ean8, "9638507", 80, Hri::Below, 3)]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x03, 0x02, 0x02, 0x50, b'5', b'9', b'0', b'1', b'2', b'3', b'4', b'1',
                b'2', b'3', b'4', b'5', 0x1E
            ],
            &p
        ),
        [barcode(
            BarcodeKind::Ean13,
            "590123412345",
            80,
            Hri::Below,
            3
        )]
    );
    assert_eq!(
        star_decode(
            &[0x1B, 0x62, 0x04, 0x02, 0x02, 0x50, b'A', b'B', b'C', 0x1E],
            &p
        ),
        [barcode(BarcodeKind::Code39, "ABC", 80, Hri::Below, 3)]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x05, 0x02, 0x08, 0x50, b'1', b'2', b'3', b'4', 0x1E
            ],
            &p
        ),
        [barcode(BarcodeKind::Itf, "1234", 80, Hri::Below, 3)]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x03, 0x03, 0x02, 0x50, b'5', b'9', b'0', b'1', b'2', b'3', b'4', b'1',
                b'2', b'3', b'4', b'5', 0x1E
            ],
            &p
        ),
        [barcode(
            BarcodeKind::Ean13,
            "590123412345",
            80,
            Hri::None,
            3
        )]
    );
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x03, 0x04, 0x02, 0x50, b'5', b'9', b'0', b'1', b'2', b'3', b'4', b'1',
                b'2', b'3', b'4', b'5', 0x1E
            ],
            &p
        ),
        [barcode(
            BarcodeKind::Ean13,
            "590123412345",
            80,
            Hri::Below,
            3
        )]
    );
    // A height byte that is the terminator byte.
    assert_eq!(
        star_decode(
            &[
                0x1B, 0x62, 0x03, 0x02, 0x02, 0x1E, b'5', b'9', b'0', b'1', b'2', b'3', b'4', b'1',
                b'2', b'3', b'4', b'5', 0x1E
            ],
            &p
        ),
        [barcode(
            BarcodeKind::Ean13,
            "590123412345",
            30,
            Hri::Below,
            3
        )]
    );
}

#[test]
fn barcode_refusals_keep_the_whole_command() {
    let p = tsp();
    let data = *b"590123412345";
    for head in [
        &[0x1B, 0x62, 0x07, 0x02, 0x02, 0x50][..],
        &[0x1B, 0x62, 0x30, 0x02, 0x02, 0x50][..],
        &[0x1B, 0x62, 0x37, 0x02, 0x02, 0x50][..],
        &[0x1B, 0x62, 0x03, 0x05, 0x02, 0x50][..],
        &[0x1B, 0x62, 0x03, 0x02, 0x04, 0x50][..],
        &[0x1B, 0x62, 0x03, 0x02, 0x0A, 0x50][..],
        &[0x1B, 0x62, 0x03, 0x02, 0x02, 0x00][..],
        &[0x1B, 0x62, 0x05, 0x02, 0x02, 0x50][..],
        &[0x1B, 0x62, 0x05, 0x02, 0x0A, 0x50][..],
    ] {
        let input = [head, &data[..], &[0x1E][..]].concat();
        assert_eq!(star_decode(&input, &p), [unknown(&input)], "{head:02X?}");
    }
    let no_rs = [0x1B, 0x62, 0x03, 0x02, 0x02, 0x50, 0x30];
    assert_eq!(star_decode(&no_rs, &p), [unknown(&no_rs)]);
}

#[test]
fn qr_setting_and_block_edges_are_refused() {
    let p = tsp();
    let s0_three = [0x1B, 0x1D, 0x79, 0x53, 0x30, 0x03];
    assert_eq!(star_decode(&s0_three, &p), [unknown(&s0_three)]);
    let s_two_zero = [0x1B, 0x1D, 0x79, 0x53, 0x32, 0x00];
    assert_eq!(star_decode(&s_two_zero, &p), [unknown(&s_two_zero)]);
    let setting_three = [0x1B, 0x1D, 0x79, 0x53, 0x33, 0x01];
    assert_eq!(star_decode(&setting_three, &p), [unknown(&setting_three)]);
    // The module upper bound, 12, prints.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x53, 0x32, 0x0C];
    bytes.extend([0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x01, 0x00, b'A']);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    assert_eq!(
        star_decode(&bytes, &p),
        [Op::Qr {
            data: String::from("A"),
            module: 12,
            ecc: Ecc::L
        }]
    );
    // A block count of zero is outside the form.
    let no_blocks = [0x1B, 0x1D, 0x79, 0x44, 0x32, 0x00];
    assert_eq!(star_decode(&no_blocks, &p), [unknown(&no_blocks)]);
    // A block type of zero ends the command at its header, so the block's
    // data decodes on its own (2.3.15:4137).
    let kind_zero = [0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x00, 0x01, 0x00, b'A'];
    assert_eq!(
        star_decode(&kind_zero, &p),
        [unknown(&kind_zero[..9]), Op::Text(String::from("A"))]
    );
    // A one-block payload needs at least one byte.
    let empty = [0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0x00, 0x00];
    assert_eq!(star_decode(&empty, &p), [unknown(&empty)]);
    // A counted block needs at least one byte too.
    let empty_block = [0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x00, 0x00];
    assert_eq!(star_decode(&empty_block, &p), [unknown(&empty_block)]);
    // Init resets the ECC and module settings along with the payload.
    let bytes = [
        &[0x1B, 0x1D, 0x79, 0x53, 0x31, 0x03][..],
        &[0x1B, 0x1D, 0x79, 0x53, 0x32, 0x0C][..],
        &[0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0x01, 0x00, b'A'][..],
        &[0x1B, 0x40][..],
        &[0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0x01, 0x00, b'B'][..],
        &[0x1B, 0x1D, 0x79, 0x50][..],
    ]
    .concat();
    assert_eq!(
        star_decode(&bytes, &p),
        [
            Op::Init,
            Op::Qr {
                data: String::from("B"),
                module: 3,
                ecc: Ecc::L
            }
        ]
    );
    // ECC 0 after another level decodes as L.
    let bytes = [
        &[0x1B, 0x1D, 0x79, 0x53, 0x31, 0x03][..],
        &[0x1B, 0x1D, 0x79, 0x53, 0x31, 0x00][..],
        &[0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x01, 0x00, b'A'][..],
        &[0x1B, 0x1D, 0x79, 0x50][..],
    ]
    .concat();
    assert_eq!(
        star_decode(&bytes, &p),
        [Op::Qr {
            data: String::from("A"),
            module: 3,
            ecc: Ecc::L
        }]
    );
}

#[test]
fn truncated_symbol_commands_keep_their_bytes() {
    let p = tsp();
    let truncated_s = [0x1B, 0x1D, 0x79, 0x53, 0x31];
    assert_eq!(star_decode(&truncated_s, &p), [unknown(&truncated_s)]);
    let d_sub = [0x1B, 0x1D, 0x79, 0x44, 0x39, 0x41];
    assert_eq!(
        star_decode(&d_sub, &p),
        [
            unknown(&[0x1B, 0x1D, 0x79, 0x44]),
            Op::Text(String::from("9A"))
        ]
    );
    let truncated_d1 = [0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xFF];
    assert_eq!(star_decode(&truncated_d1, &p), [unknown(&truncated_d1)]);
    let truncated_d2 = [0x1B, 0x1D, 0x79, 0x44, 0x32];
    assert_eq!(star_decode(&truncated_d2, &p), [unknown(&truncated_d2)]);
    let truncated_b = [0x1B, 0x62, 0x03, 0x02, 0x02];
    assert_eq!(star_decode(&truncated_b, &p), [unknown(&truncated_b)]);
    // The last byte is printable, so a shorter window would show as text.
    let truncated_b_text = [0x1B, 0x62, 0x03, 0x02, b'A'];
    assert_eq!(
        star_decode(&truncated_b_text, &p),
        [unknown(&truncated_b_text)]
    );
}

#[test]
fn qr_state_survives_init_and_later_data_replaces() {
    let p = tsp();
    // The D 1 upper bound, 7089 bytes, stores and prints.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xB1, 0x1B];
    bytes.extend(vec![b'A'; 7089]);
    // A later D 1 replaces the stored payload instead of appending to it.
    bytes.extend([0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0x01, 0x00, b'B']);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    assert_eq!(
        star_decode(&bytes, &p),
        [Op::Qr {
            data: String::from("B"),
            module: 3,
            ecc: Ecc::L
        }]
    );
    // Init drops the payload and settings but not the emitted-payload count:
    // 147 maximum-size prints fill most of the 1 MiB bound, so a print after
    // Init is refused.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xB1, 0x1B];
    bytes.extend(vec![b'A'; 7089]);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50].repeat(147));
    bytes.extend([0x1B, 0x40]);
    bytes.extend([0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xB1, 0x1B]);
    bytes.extend(vec![b'A'; 7089]);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    let ops = star_decode(&bytes, &p);
    assert_eq!(ops.len(), 149);
    assert_eq!(
        ops[..147]
            .iter()
            .filter(|op| matches!(op, Op::Qr { .. }))
            .count(),
        147
    );
    assert_eq!(ops[147], Op::Init);
    assert_eq!(ops[148], unknown(&[0x1B, 0x1D, 0x79, 0x50]));
}

#[test]
fn barcode_parameter_edges_decode_or_are_refused() {
    let p = tsp();
    let op = |kind: BarcodeKind, data: &str, height: u8, hri: Hri, module: u8| Op::Barcode {
        kind,
        data: String::from(data),
        height,
        hri,
        module,
    };
    // n1 aliases 48 and 55 are outside 49..=54; 54 is Code 128.
    let n1_low = [0x1B, 0x62, 0x30, 0x32, 0x32, 0x50, b'A', 0x1E];
    assert_eq!(star_decode(&n1_low, &p), [unknown(&n1_low)]);
    let n1_high = [0x1B, 0x62, 0x37, 0x32, 0x32, 0x50, b'A', 0x1E];
    assert_eq!(star_decode(&n1_high, &p), [unknown(&n1_high)]);
    assert_eq!(
        star_decode(&[0x1B, 0x62, 0x36, 0x32, 0x32, 0x50, b'A', 0x1E], &p),
        [op(BarcodeKind::Code128, "A", 80, Hri::Below, 3)]
    );
    // n2 49 and 51 are None; 52 is Below; 53 is outside the form.
    for n2 in [0x31, 0x33] {
        assert_eq!(
            star_decode(
                &[
                    0x1B, 0x62, 0x03, n2, 0x32, 0x50, b'1', b'2', b'3', b'4', b'1', b'2', b'3',
                    b'4', b'1', b'2', 0x1E
                ],
                &p
            ),
            [op(BarcodeKind::Ean13, "1234123412", 80, Hri::None, 3)]
        );
    }
    assert_eq!(
        star_decode(&[0x1B, 0x62, 0x03, 0x34, 0x32, 0x50, b'1', 0x1E], &p),
        [op(BarcodeKind::Ean13, "1", 80, Hri::Below, 3)]
    );
    let n2_high = [0x1B, 0x62, 0x03, 0x35, 0x32, 0x50, b'1', 0x1E];
    assert_eq!(star_decode(&n2_high, &p), [unknown(&n2_high)]);
    // Non-ITF n3 1 and 3 are modules 2 and 4, binary and ASCII.
    for (n3, module) in [(0x01, 2), (0x03, 4), (0x31, 2), (0x33, 4)] {
        assert_eq!(
            star_decode(&[0x1B, 0x62, 0x03, 0x02, n3, 0x50, b'1', 0x1E], &p),
            [op(BarcodeKind::Ean13, "1", 80, Hri::Below, module)]
        );
    }
    let n3_high = [0x1B, 0x62, 0x03, 0x02, 0x34, 0x50, b'1', 0x1E];
    assert_eq!(star_decode(&n3_high, &p), [unknown(&n3_high)]);
    // ITF n3 7 and 9 are modules 2 and 4; 57 is module 4.
    for (n3, module) in [(0x07, 2), (0x09, 4), (0x39, 4)] {
        assert_eq!(
            star_decode(&[0x1B, 0x62, 0x05, 0x02, n3, 0x50, b'1', b'2', 0x1E], &p),
            [op(BarcodeKind::Itf, "12", 80, Hri::Below, module)]
        );
    }
    // The tallest bar.
    assert_eq!(
        star_decode(&[0x1B, 0x62, 0x03, 0x02, 0x02, 0xFF, b'1', 0x1E], &p),
        [op(BarcodeKind::Ean13, "1", 255, Hri::Below, 3)]
    );
}

#[test]
fn qr_payload_bound_is_inclusive() {
    let p = tsp();
    const LIMIT: usize = 1_048_576;
    // 147 maximum-size symbols emit 1,042,083 bytes, leaving 6,493.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xB1, 0x1B];
    bytes.extend(vec![b'A'; 7089]);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50].repeat(147));
    // A print that brings the total exactly to the bound succeeds.
    let rest = LIMIT - 147 * 7089;
    bytes.extend([
        0x1B,
        0x1D,
        0x79,
        0x44,
        0x31,
        0x00,
        (rest & 0xFF) as u8,
        (rest >> 8) as u8,
    ]);
    bytes.extend(vec![b'A'; rest]);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    // The next print is over the bound.
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    let ops = star_decode(&bytes, &p);
    assert_eq!(ops.len(), 149);
    match &ops[147] {
        Op::Qr { data, module, ecc } => {
            assert_eq!(data.len(), rest);
            assert_eq!(*module, 3);
            assert_eq!(*ecc, Ecc::L);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(ops[148], unknown(&[0x1B, 0x1D, 0x79, 0x50]));
}

#[test]
fn qr_data_one_byte_over_the_cap_is_refused() {
    let p = tsp();
    // `D 1` accepts at most 7,089 bytes. A count of 7,090 leaves the whole
    // command unknown and clears the payload, so the following print is
    // unknown as well.
    let mut bytes = vec![0x1B, 0x1D, 0x79, 0x44, 0x31, 0x00, 0xB2, 0x1B];
    bytes.extend(vec![b'A'; 7090]);
    bytes.extend([0x1B, 0x1D, 0x79, 0x50]);
    assert_eq!(star_decode(&bytes, &p), [unknown(&bytes)]);
}

#[test]
fn a_payloadless_print_keeps_only_its_own_bytes() {
    let p = tsp();
    assert_eq!(
        star_decode(&[0x1B, 0x1D, 0x79, 0x50, b'Z'], &p),
        [
            unknown(&[0x1B, 0x1D, 0x79, 0x50]),
            Op::Text(String::from("Z"))
        ]
    );
}
