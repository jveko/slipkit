//! StarPRNT stream structure and paper accounting.
#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

use std::collections::BTreeSet;

use slipkit_core::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
use slipkit_core::profile::{
    Capabilities, CodePageSlot, Media, MediaKind, PrinterFont, Profile, Protocol,
};
use slipkit_core::protocol::{Op, encode};

use common::star_walker::{EMULATOR_COMMANDS, EXTENSIONS, WALKER_COMMANDS, walk};

fn profile_with(compressed: bool, tear_bar: bool) -> Profile {
    Profile {
        id: "star-walker-test".into(),
        name: "Star walker test".into(),
        vendor: "Star".into(),
        notes: String::new(),
        protocol: Protocol::StarPrnt,
        media: Media {
            kind: MediaKind::Roll,
            dpi: Some(203),
            width_mm: Some(72.0),
            width_dots: Some(576),
        },
        fonts: vec![
            PrinterFont {
                index: 0,
                name: "Font A".into(),
                columns: 48,
                cell_width: Some(12),
                cell_height: Some(24),
            },
            PrinterFont {
                index: 1,
                name: "Font B".into(),
                columns: 64,
                cell_width: Some(9),
                cell_height: Some(24),
            },
        ],
        code_pages: vec![
            CodePageSlot {
                slot: 0,
                name: "Normal".into(),
            },
            CodePageSlot {
                slot: 1,
                name: "CP437".into(),
            },
        ],
        caps: Capabilities {
            barcode_b: true,
            bit_image_raster: true,
            raster_compressed: compressed,
            tear_bar,
            qr: true,
            cut_full: true,
            cut_partial: true,
            pulse_standard: true,
            max_magnification: 6,
            max_qr_version: 40,
            ..Capabilities::default()
        },
    }
}

fn raster_bytes(blank: bool) -> Vec<u8> {
    // 16x8 dots: 2 width bytes per row, 8 rows.
    let data: Vec<u8> = if blank {
        vec![0; 16]
    } else {
        (0..16).collect()
    };
    slipkit_core::protocol::Bitmap::from_data(16, 8, data)
        .unwrap()
        .data()
        .to_vec()
}

fn sample_ops(extra: bool) -> Vec<Op> {
    let bitmap = slipkit_core::protocol::Bitmap::from_data(16, 8, raster_bytes(true)).unwrap();
    let mut ops = vec![
        Op::Init,
        Op::KanjiMode(false),
        Op::KanjiMode(true),
        Op::InternationalCharacterSet(0),
        Op::CodePage(1),
        Op::Bold(true),
        Op::Bold(false),
        Op::Underline(true),
        Op::Invert(true),
        Op::Invert(false),
        Op::Size {
            width: 2,
            height: 3,
        },
        Op::Font(Font::B),
        Op::Font(Font::A),
        Op::Align(TextAlign::Center),
        Op::Align(TextAlign::Left),
        Op::LineSpacing(48),
        Op::LineFeed,
        Op::LineSpacingDefault,
        Op::LineFeed,
        Op::Text("Hi".into()),
        Op::FeedLines(2),
        Op::FeedDots(10),
        Op::Raster(bitmap),
        Op::Qr {
            data: "AB".into(),
            module: 6,
            ecc: Ecc::M,
        },
        Op::Barcode {
            kind: BarcodeKind::Ean13,
            data: "400638133393".into(),
            height: 80,
            hri: Hri::Below,
            module: 3,
        },
        Op::Cut(CutMode::Full),
        Op::Cut(CutMode::Partial),
        Op::Drawer {
            pin: 2,
            on_ms: 100,
            off_ms: 500,
        },
    ];
    if extra {
        ops.push(Op::TearOff);
    }
    ops
}

#[test]
fn walker_accepts_the_frozen_command_list() {
    let mut seen = BTreeSet::new();
    for (profile, ops) in [
        (profile_with(false, false), sample_ops(false)),
        (profile_with(true, true), sample_ops(true)),
    ] {
        let bytes = encode(&ops, &profile).expect("the sample encodes");
        let walked = walk(&bytes, &profile).expect("the sample walks");
        seen.extend(walked.seen);
    }
    let expected: BTreeSet<&'static str> = WALKER_COMMANDS.iter().copied().collect();
    assert_eq!(seen, expected, "the sample exercises every walker command");
    let emulator: BTreeSet<&'static str> = EMULATOR_COMMANDS.iter().copied().collect();
    let extensions: BTreeSet<&'static str> = EXTENSIONS.iter().map(|(name, _)| *name).collect();
    let outside: BTreeSet<&'static str> = WALKER_COMMANDS
        .iter()
        .copied()
        .filter(|command| !emulator.contains(command) && !extensions.contains(command))
        .collect();
    assert!(
        outside.is_empty(),
        "walker commands outside the emulator list and extensions: {outside:?}"
    );
    let not_in_emulator: BTreeSet<&'static str> = WALKER_COMMANDS
        .iter()
        .copied()
        .filter(|command| !emulator.contains(command))
        .collect();
    assert_eq!(not_in_emulator, BTreeSet::from(["ESC GS X"]));
    for (_, citation) in EXTENSIONS {
        assert!(!citation.is_empty());
    }
}

#[test]
fn walker_sums_paper() {
    let profile = profile_with(false, false);
    let cases: Vec<(Vec<u8>, u32)> = vec![
        (vec![0x0a], 32),
        (vec![0x1b, b'z', 0, 0x0a], 24),
        (vec![0x1b, b'z', 0, 0x1b, b'a', 0x02], 48),
        (vec![0x1b, 0x49, 0x30], 48),
        (vec![0x1b, 0x61, 0x02], 64),
        (vec![0x1b, 0x1d, b'S', 1, 1, 0, 3, 0, 0, 0, 0, 0], 3),
        (
            vec![0x1b, 0x1d, b'X', 1, 1, 0, 4, 0, 2, 0, 0, 0, 0, 0xfd, 0x00],
            4,
        ),
        (
            encode(
                &[Op::Qr {
                    data: "AB".into(),
                    module: 6,
                    ecc: Ecc::M,
                }],
                &profile,
            )
            .unwrap(),
            126,
        ),
        (
            encode(
                &[Op::Barcode {
                    kind: BarcodeKind::Ean13,
                    data: "400638133393".into(),
                    height: 80,
                    hri: Hri::Below,
                    module: 3,
                }],
                &profile,
            )
            .unwrap(),
            104,
        ),
    ];
    for (bytes, expected) in cases {
        assert_eq!(
            walk(&bytes, &profile).unwrap().paper_dots,
            expected,
            "{bytes:02x?}"
        );
    }
}

fn barcode_stream(kind: u8, data: &[u8], hri: u8) -> Vec<u8> {
    let mut bytes = vec![0x1b, b'b', kind, hri, 3, 80];
    bytes.extend_from_slice(data);
    bytes.push(0x1e);
    bytes
}

#[test]
fn walker_rejects_invalid_streams() {
    let profile = profile_with(false, false);
    let bad: Vec<(&str, Vec<u8>)> = vec![
        ("stray control", vec![0x00]),
        ("truncated", vec![0x1b]),
        ("bad drawer device", vec![0x1b, 0x07, 1, 1, 0x20]),
        ("ESC i over the cap", vec![0x1b, b'i', 6, 0]),
        ("ESC R outside the defined set", vec![0x1b, b'R', 15]),
        ("out-of-profile code page", vec![0x1b, 0x1d, b't', 9]),
        (
            "ESC GS y S 0 model 1",
            vec![0x1b, 0x1d, b'y', b'S', b'0', 1],
        ),
        ("QR block count 0", {
            let mut b = vec![0x1b, 0x1d, b'y', b'D', b'2', 0, 3, 1, 0];
            b.push(b'A');
            b
        }),
        ("QR data type 1", {
            let mut b = vec![0x1b, 0x1d, b'y', b'D', b'2', 1, 1, 1, 0];
            b.push(b'A');
            b
        }),
        ("QR print without data", vec![0x1b, 0x1d, b'y', b'P']),
        (
            "EAN-13 bad check digit",
            barcode_stream(3, b"4006381333932", 2),
        ),
        ("odd ITF", barcode_stream(5, b"123", 1)),
        ("Code 39 lowercase", barcode_stream(4, b"abc", 1)),
        ("Code 128 without set prefix", barcode_stream(6, b"AB", 1)),
        (
            "raw raster payload short",
            vec![0x1b, 0x1d, b'S', 1, 1, 0, 3, 0, 0, 0, 0],
        ),
        (
            "compressed raster length mismatch",
            vec![0x1b, 0x1d, b'X', 1, 1, 0, 4, 0, 2, 0, 0, 0, 0, 0x00, 0x00],
        ),
        ("ESC d above the defined set", vec![0x1b, b'd', 4]),
        ("ESC BEL n1 below one", vec![0x1b, 0x07, 0, 1, 0x07]),
        ("ESC a above 127", vec![0x1b, b'a', 0x80]),
        ("ESC GS S x above 128", {
            let mut b = vec![0x1b, 0x1d, b'S', 1, 129, 0, 1, 0, 0];
            b.extend(std::iter::repeat_n(0u8, 129));
            b
        }),
        ("ESC GS X y above 800", {
            let mut packed = Vec::new();
            for _ in 0..6 {
                packed.extend([0x81, 0x00]);
            }
            packed.push(32);
            packed.extend(std::iter::repeat_n(0u8, 33));
            let mut b = vec![0x1b, 0x1d, b'X', 1, 1, 0, 0x21, 0x03];
            b.extend((packed.len() as u32).to_le_bytes());
            b.push(0);
            b.extend(packed);
            b
        }),
        ("QR print after ESC @", {
            let mut b = vec![0x1b, 0x1d, b'y', b'S', b'1', 1];
            b.extend([0x1b, 0x1d, b'y', b'S', b'2', 3]);
            b.extend([0x1b, 0x1d, b'y', b'D', b'2', 1, 3, 1, 0]);
            b.push(b'A');
            b.extend([0x1b, b'@']);
            b.extend([0x1b, 0x1d, b'y', b'P']);
            b
        }),
        ("stray DEL", vec![0x7f]),
    ];
    for (name, bytes) in bad {
        assert!(walk(&bytes, &profile).is_err(), "{name} must be rejected");
    }
    let mut sml = profile.clone();
    sml.id = "SM-L200".into();
    let mut tall = vec![0x1b, 0x1d, b'S', 1, 1, 0, 0x81, 0x0c, 0];
    tall.extend(std::iter::repeat_n(0u8, 3201));
    assert!(
        walk(&tall, &sml).is_err(),
        "the SM-L200 3200-row limit must reject 3201 rows"
    );
}

#[test]
fn walker_enforces_the_qr_profile_limits() {
    let profile = profile_with(false, false);
    let bytes = encode(
        &[Op::Qr {
            data: "ABCDEFGHIJKLMNOPQRST".into(),
            module: 6,
            ecc: Ecc::M,
        }],
        &profile,
    )
    .expect("a version 2 symbol encodes");
    let mut capped = profile.clone();
    capped.caps.max_qr_version = 1;
    assert!(
        walk(&bytes, &capped).is_err(),
        "a version 2 symbol must exceed the version cap"
    );

    let mut oversized = vec![0x1b, 0x1d, b'y', b'D', b'2', 1, 3, 0xb1, 0x1b];
    oversized.extend(std::iter::repeat_n(b'A', 7089));
    oversized.extend([0x1b, 0x1d, b'y', b'P']);
    assert!(
        walk(&oversized, &profile).is_err(),
        "7089 bytes must exceed every capacity"
    );
}
