//! Direct decoding of StarPRNT command forms.
#![cfg(feature = "builtin-profiles")]

use proptest::prelude::*;
use slipkit_core::model::{Font, TextAlign};
use slipkit_core::profile::{Profile, Protocol, by_id};
use slipkit_core::protocol::{Op, decode, starprnt::decode as star_decode};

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
