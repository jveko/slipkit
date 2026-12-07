//! StarPRNT stream structure and paper accounting.
#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

use std::collections::BTreeSet;

use proptest::prelude::*;
use proptest::strategy::BoxedStrategy;
use slipkit_core::model::{BarcodeKind, CutMode, Ecc, Font, Hri, Length, Qr, Style, TextAlign};
use slipkit_core::profile::{
    Capabilities, CodePageSlot, Media, MediaKind, PrinterFont, Profile, Protocol,
};
use slipkit_core::protocol::{Op, encode};
use slipkit_core::{Document, Node};

use common::cases;
use common::docgen::DocNode;
use common::star_walker::{EMULATOR_COMMANDS, EXTENSIONS, WALKER_COMMANDS, walk};

fn profile_with(compressed: bool, tear_bar: bool) -> Profile {
    Profile {
        id: "star-walker-test".into(),
        name: "Star walker test".into(),
        vendor: "Star".into(),
        notes: String::new(),
        aliases: Vec::new(),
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

/// Byte-mode capacities of QR versions 1 to 40 at level L, from ISO/IEC 18004.
///
/// This is a third copy, independent of `qr.rs` and `star_walker.rs`, so an
/// error in either table fails the boundary assertions.
const QR_CAPACITY_L: [u16; 40] = [
    17, 32, 53, 78, 106, 134, 154, 192, 230, 271, 321, 367, 425, 458, 520, 586, 644, 718, 792, 858,
    929, 1003, 1091, 1171, 1273, 1367, 1465, 1528, 1628, 1732, 1840, 1952, 2068, 2188, 2303, 2431,
    2563, 2699, 2809, 2953,
];

/// Byte-mode capacities of QR versions 1 to 40 at level M.
const QR_CAPACITY_M: [u16; 40] = [
    14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 362, 412, 450, 504, 560, 624, 666,
    711, 779, 857, 911, 997, 1059, 1125, 1190, 1264, 1370, 1452, 1538, 1628, 1722, 1809, 1911,
    1989, 2099, 2213, 2331,
];

/// Byte-mode capacities of QR versions 1 to 40 at level Q.
const QR_CAPACITY_Q: [u16; 40] = [
    11, 20, 32, 46, 60, 74, 86, 108, 130, 151, 177, 203, 241, 258, 292, 322, 364, 394, 442, 482,
    509, 565, 611, 661, 715, 751, 805, 868, 908, 982, 1030, 1112, 1168, 1228, 1283, 1351, 1423,
    1499, 1579, 1663,
];

/// Byte-mode capacities of QR versions 1 to 40 at level H.
const QR_CAPACITY_H: [u16; 40] = [
    7, 14, 24, 34, 44, 58, 64, 84, 98, 119, 137, 155, 177, 194, 220, 250, 280, 310, 338, 382, 403,
    439, 461, 511, 535, 593, 625, 658, 698, 742, 790, 842, 898, 958, 983, 1051, 1093, 1139, 1219,
    1273,
];

fn qr_capacities(ecc: Ecc) -> &'static [u16; 40] {
    match ecc {
        Ecc::L => &QR_CAPACITY_L,
        Ecc::M => &QR_CAPACITY_M,
        Ecc::Q => &QR_CAPACITY_Q,
        Ecc::H => &QR_CAPACITY_H,
    }
}

/// Asserts one QR payload lowers and walks at the expected number of cells.
fn check_qr_boundary(profile: &Profile, data: &str, ecc: Ecc, module: u8, cells: u32) {
    let document = Document::new(Node::Qr(Qr {
        data: data.into(),
        module: Some(module),
        ecc: Some(ecc),
        style: Style::default(),
    }));
    let laid = slipkit_core::layout::layout(&document, profile);
    let leaf = laid
        .leaves
        .iter()
        .find(|leaf| matches!(leaf.node, Node::Qr(_)))
        .expect("the document has a QR leaf");
    let expected = u32::from(module) * cells;
    assert_eq!(
        leaf.height,
        expected,
        "{} bytes at {ecc:?} lay out as {cells} cells",
        data.len()
    );
    let ops = [Op::Qr {
        data: data.into(),
        module,
        ecc,
    }];
    let bytes = encode(&ops, profile).expect("the boundary payload encodes");
    let walked = walk(&bytes, profile).expect("the boundary payload walks");
    assert_eq!(
        walked.paper_dots,
        expected,
        "{} bytes at {ecc:?} walk as {cells} cells",
        data.len()
    );
}

#[test]
fn qr_capacity_boundaries_match_both_tables() {
    let profile = slipkit::profile::by_id("TSP100IV").expect("the profile exists");
    let module = 6_u8;
    for ecc in [Ecc::L, Ecc::M, Ecc::Q, Ecc::H] {
        let capacities = qr_capacities(ecc);
        for version in 1..=40usize {
            let capacity = usize::from(capacities[version - 1]);
            let cells = 21 + 4 * (version as u32 - 1);
            check_qr_boundary(&profile, &"A".repeat(capacity), ecc, module, cells);
            let overflow = "A".repeat(capacity + 1);
            if version == 40 {
                let ops = [Op::Qr {
                    data: overflow,
                    module,
                    ecc,
                }];
                assert!(
                    encode(&ops, &profile).is_err(),
                    "{ecc:?} version 40 plus one byte must fail"
                );
            } else {
                check_qr_boundary(&profile, &overflow, ecc, module, cells + 4);
            }
        }
    }
}

fn star_profiles() -> Vec<Profile> {
    slipkit_core::profile::builtin()
        .unwrap()
        .iter()
        .filter(|p| p.protocol == Protocol::StarPrnt)
        .cloned()
        .collect()
}

#[test]
fn valid_operations_walk_cleanly() {
    let profiles = star_profiles();
    assert_eq!(profiles.len(), 9);
    let seed = 0x5eed_c0de_1234_5678_u64;
    let variants = std::cell::RefCell::new(BTreeSet::new());
    for (index, profile) in profiles.iter().enumerate() {
        let config = proptest::test_runner::Config {
            cases: cases(64),
            rng_seed: proptest::test_runner::RngSeed::Fixed(seed ^ index as u64),
            failure_persistence: None,
            ..proptest::test_runner::Config::default()
        };
        let mut runner = proptest::test_runner::TestRunner::new(config);
        let strategy = op_strategy(profile);
        runner
            .run(&strategy, |ops| {
                for op in &ops {
                    variants.borrow_mut().insert(variant_name(op));
                }
                let bytes = encode(&ops, profile).map_err(|e| {
                    proptest::test_runner::TestCaseError::fail(format!("encode: {e}"))
                })?;
                walk(&bytes, profile).map_err(proptest::test_runner::TestCaseError::fail)?;
                Ok(())
            })
            .expect("all generated operations encode and walk");
    }
    for variant in EXPECTED_VARIANTS {
        assert!(
            variants.borrow().contains(variant),
            "the strategy generates {variant}"
        );
    }
}

#[test]
fn star_documents_walk_cleanly() {
    let painter = slipkit::Painter::new().unwrap();
    let profiles = star_profiles();
    let seed = 0x0dd_ba11_1234_5678_u64;
    let total_ok = std::cell::Cell::new(0_u32);
    let total = std::cell::Cell::new(0_u32);
    let kinds = std::cell::RefCell::new(BTreeSet::new());
    for (index, profile) in profiles.iter().enumerate() {
        let config = proptest::test_runner::Config {
            cases: cases(24),
            rng_seed: proptest::test_runner::RngSeed::Fixed(seed ^ index as u64),
            failure_persistence: None,
            ..proptest::test_runner::Config::default()
        };
        let mut runner = proptest::test_runner::TestRunner::new(config);
        let strategy = document_strategy(profile);
        let per_profile_ok = std::cell::Cell::new(0_u32);
        let per_profile_all = std::cell::Cell::new(0_u32);
        runner
            .run(&strategy, |document| {
                collect_kinds(&document.root, &mut kinds.borrow_mut());
                for mode in [slipkit::RenderMode::Auto, slipkit::RenderMode::Raster] {
                    per_profile_all.set(per_profile_all.get() + 1);
                    total.set(total.get() + 1);
                    if let Ok(output) = slipkit::Encoder::new(profile)
                        .painter(&painter)
                        .mode(mode)
                        .encode(&document)
                    {
                        walk(&output.bytes, profile)
                            .map_err(proptest::test_runner::TestCaseError::fail)?;
                        per_profile_ok.set(per_profile_ok.get() + 1);
                        total_ok.set(total_ok.get() + 1);
                    }
                }
                Ok(())
            })
            .expect("the document generator runs");
        println!(
            "{}: {}/{} successes",
            profile.id,
            per_profile_ok.get(),
            per_profile_all.get()
        );
        assert!(
            per_profile_ok.get() * 10 >= per_profile_all.get() * 9,
            "{}: {}/{} successes",
            profile.id,
            per_profile_ok.get(),
            per_profile_all.get()
        );
    }
    for kind in [
        "text", "qr", "barcode", "image", "divider", "spacer", "feed", "cut", "drawer",
    ] {
        assert!(
            kinds.borrow().contains(kind),
            "the generator produces {kind}"
        );
    }
    assert!(
        total_ok.get() * 20 >= total.get() * 19,
        "overall {}/{} successes",
        total_ok.get(),
        total.get()
    );
}

fn variant_name(op: &Op) -> &'static str {
    match op {
        Op::Init => "init",
        Op::KanjiMode(_) => "kanji_mode",
        Op::InternationalCharacterSet(_) => "international_character_set",
        Op::MotionUnits { .. } => "motion_units",
        Op::Bold(_) => "bold",
        Op::Underline(_) => "underline",
        Op::Invert(_) => "invert",
        Op::Size { .. } => "size",
        Op::Font(_) => "font",
        Op::Align(_) => "align",
        Op::LineSpacing(_) => "line_spacing",
        Op::LineSpacingDefault => "line_spacing_default",
        Op::CodePage(_) => "code_page",
        Op::Text(_) => "text",
        Op::LineFeed => "line_feed",
        Op::FeedLines(_) => "feed_lines",
        Op::FeedDots(_) => "feed_dots",
        Op::Raster(_) => "raster",
        Op::Qr { .. } => "qr",
        Op::Barcode { .. } => "barcode",
        Op::Cut(_) => "cut",
        Op::TearOff => "tear_off",
        Op::Drawer { .. } => "drawer",
        _ => "unknown",
    }
}

const EXPECTED_VARIANTS: &[&str] = &[
    "init",
    "kanji_mode",
    "international_character_set",
    "motion_units",
    "bold",
    "underline",
    "invert",
    "size",
    "font",
    "align",
    "line_spacing",
    "line_spacing_default",
    "code_page",
    "text",
    "line_feed",
    "feed_lines",
    "feed_dots",
    "raster",
    "qr",
    "barcode",
    "cut",
    "tear_off",
    "drawer",
];

fn printable(max: usize) -> impl Strategy<Value = String> {
    proptest::string::string_regex(&format!("[ -~]{{1,{max}}}")).unwrap()
}

fn digits(n: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0u8..10, n).prop_map(|digits| {
        digits
            .into_iter()
            .map(|digit| char::from(b'0' + digit))
            .collect()
    })
}

fn check(body: &str) -> String {
    let sum: u32 = body
        .bytes()
        .rev()
        .enumerate()
        .map(|(index, digit)| u32::from(digit - b'0') * if index % 2 == 0 { 3 } else { 1 })
        .sum();
    format!("{body}{}", (10 - sum % 10) % 10)
}

fn barcode_data(code_max: usize, itf_max: usize) -> impl Strategy<Value = (BarcodeKind, String)> {
    prop_oneof![
        digits(12).prop_map(|body| (BarcodeKind::Ean13, check(&body))),
        digits(7).prop_map(|body| (BarcodeKind::Ean8, check(&body))),
        digits(11).prop_map(|body| (BarcodeKind::Upca, check(&body))),
        (1..=itf_max / 2)
            .prop_flat_map(|count| digits(2 * count))
            .prop_map(|body| (BarcodeKind::Itf, body)),
        proptest::string::string_regex(&format!("[0-9A-Z $%+./-]{{1,{code_max}}}"))
            .unwrap()
            .prop_map(|body| (BarcodeKind::Code39, body)),
        proptest::string::string_regex(&format!("[!-~]{{1,{code_max}}}"))
            .unwrap()
            .prop_map(|body| (BarcodeKind::Code128, body)),
    ]
}

fn ecc() -> impl Strategy<Value = Ecc> {
    prop_oneof![Just(Ecc::L), Just(Ecc::M), Just(Ecc::Q), Just(Ecc::H)]
}

fn star_max(profile: &Profile) -> u8 {
    let limit = if profile.caps.max_magnification == 0 {
        6
    } else {
        profile.caps.max_magnification
    };
    limit.min(6)
}

fn op_choice(profile: &Profile) -> BoxedStrategy<Op> {
    let max = star_max(profile);
    let slots: Vec<u8> = profile
        .code_pages
        .iter()
        .filter(|page| page.name.starts_with("CP"))
        .map(|page| page.slot)
        .collect();
    let mut choices: Vec<BoxedStrategy<Op>> = vec![
        Just(Op::Init).boxed(),
        any::<bool>().prop_map(Op::KanjiMode).boxed(),
        Just(Op::InternationalCharacterSet(0)).boxed(),
        (0u8..=255)
            .prop_map(|units| Op::MotionUnits {
                horizontal: units,
                vertical: units,
            })
            .boxed(),
        any::<bool>().prop_map(Op::Bold).boxed(),
        any::<bool>().prop_map(Op::Underline).boxed(),
        any::<bool>().prop_map(Op::Invert).boxed(),
        (1..=max, 1..=max)
            .prop_map(|(width, height)| Op::Size { width, height })
            .boxed(),
        prop_oneof![Just(Op::Font(Font::A)), Just(Op::Font(Font::B))].boxed(),
        prop_oneof![
            Just(TextAlign::Left),
            Just(TextAlign::Center),
            Just(TextAlign::Right)
        ]
        .prop_map(Op::Align)
        .boxed(),
        (1u8..=255).prop_map(Op::LineSpacing).boxed(),
        Just(Op::LineSpacingDefault).boxed(),
        proptest::sample::select(slots)
            .prop_map(Op::CodePage)
            .boxed(),
        printable(40).prop_map(Op::Text).boxed(),
        Just(Op::LineFeed).boxed(),
        (0u8..=255).prop_map(Op::FeedLines).boxed(),
        (0u8..=255).prop_map(Op::FeedDots).boxed(),
        (1u16..=8, 1u16..=48)
            .prop_flat_map(|(bytes_wide, height)| {
                proptest::collection::vec(any::<u8>(), usize::from(bytes_wide * height)).prop_map(
                    move |data| {
                        Op::Raster(
                            slipkit_core::protocol::Bitmap::from_data(bytes_wide * 8, height, data)
                                .unwrap(),
                        )
                    },
                )
            })
            .boxed(),
        (printable(40), 1u8..=8, ecc())
            .prop_map(|(data, module, ecc)| Op::Qr { data, module, ecc })
            .boxed(),
        (
            barcode_data(12, 8),
            1u8..=255,
            prop_oneof![Just(Hri::None), Just(Hri::Below)],
            2u8..=4,
        )
            .prop_map(|((kind, data), height, hri, module)| Op::Barcode {
                kind,
                data,
                height,
                hri,
                module,
            })
            .boxed(),
    ];
    let mut cuts = Vec::new();
    if profile.caps.cut_full {
        cuts.push(CutMode::Full);
    }
    if profile.caps.cut_partial {
        cuts.push(CutMode::Partial);
    }
    if !cuts.is_empty() {
        choices.push(proptest::sample::select(cuts).prop_map(Op::Cut).boxed());
    }
    if profile.caps.tear_bar {
        choices.push(Just(Op::TearOff).boxed());
    }
    if profile.caps.pulse_standard {
        choices.push(
            (prop_oneof![Just(2u8), Just(5u8)], 1u16..=127, 1u16..=127)
                .prop_map(|(pin, on, off)| Op::Drawer {
                    pin,
                    on_ms: on * 10,
                    off_ms: off * 10,
                })
                .boxed(),
        );
    }
    proptest::strategy::Union::new(choices).boxed()
}

fn op_strategy(profile: &Profile) -> impl Strategy<Value = Vec<Op>> {
    proptest::collection::vec(op_choice(profile), 0..24)
        .prop_map(|rest| {
            let mut ops = vec![Op::Init, Op::CodePage(1)];
            for op in rest {
                if matches!(op, Op::Text(_)) {
                    ops.push(Op::CodePage(1));
                }
                let init = matches!(op, Op::Init);
                ops.push(op);
                if init {
                    ops.push(Op::CodePage(1));
                }
            }
            ops
        })
        .boxed()
}

fn style() -> BoxedStrategy<Style> {
    (
        proptest::option::of(1u8..=3),
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
        proptest::option::of(any::<bool>()),
        proptest::option::of(prop_oneof![Just(Font::A), Just(Font::B)]),
        proptest::option::of(prop_oneof![
            Just(TextAlign::Left),
            Just(TextAlign::Center),
            Just(TextAlign::Right)
        ]),
        proptest::option::of(any::<bool>()),
        proptest::option::of(0u16..=20),
        proptest::option::of(0u16..=20),
    )
        .prop_map(
            |(height, bold, underline, invert, font, align, wrap, gap, padding)| Style {
                size: height.map(|height| [1, height]),
                bold,
                underline,
                invert,
                font,
                align,
                wrap,
                gap: gap.map(Length::Dots),
                padding: padding.map(Length::Dots),
                ..Style::default()
            },
        )
        .boxed()
}

fn strip_controls(children: Vec<DocNode>) -> Vec<DocNode> {
    children
        .into_iter()
        .filter_map(|child| match child {
            DocNode::Feed(_) | DocNode::Cut(_) | DocNode::Drawer(_) => None,
            DocNode::Column { style, children } => Some(DocNode::Column {
                style,
                children: strip_controls(children),
            }),
            DocNode::Row { style, children } => Some(DocNode::Row {
                style,
                children: strip_controls(children),
            }),
            leaf => Some(leaf),
        })
        .collect()
}

fn row_children(children: Vec<DocNode>) -> Vec<DocNode> {
    strip_controls(children)
        .into_iter()
        .filter_map(|child| match child {
            DocNode::Qr { .. } | DocNode::Barcode { .. } => None,
            DocNode::Column { style, children } => Some(DocNode::Column {
                style,
                children: row_children(children),
            }),
            DocNode::Row { style, children } => Some(DocNode::Row {
                style,
                children: row_children(children),
            }),
            leaf => Some(leaf),
        })
        .collect()
}

fn document_strategy(profile: &Profile) -> impl Strategy<Value = Document> {
    let mut leaves: Vec<BoxedStrategy<DocNode>> = vec![
        (printable(18), style())
            .prop_map(|(content, style)| DocNode::Text { content, style })
            .boxed(),
        (printable(18), 1u8..=4, ecc(), style())
            .prop_map(|(data, module, ecc, style)| DocNode::Qr {
                data,
                module,
                ecc,
                style,
            })
            .boxed(),
        (
            barcode_data(12, 8),
            1u8..=120,
            prop_oneof![Just(Hri::None), Just(Hri::Below)],
            style(),
        )
            .prop_map(|((kind, data), height, hri, style)| DocNode::Barcode {
                kind,
                data,
                height,
                hri,
                style,
            })
            .boxed(),
        style().prop_map(DocNode::Image).boxed(),
        (prop_oneof![Just('-'), Just('='), Just('*')], style())
            .prop_map(|(fill, style)| DocNode::Divider { fill, style })
            .boxed(),
        style().prop_map(DocNode::Spacer).boxed(),
        (1u8..=3).prop_map(DocNode::Feed).boxed(),
    ];
    let mut cuts = Vec::new();
    if profile.caps.cut_full {
        cuts.push(CutMode::Full);
    }
    if profile.caps.cut_partial {
        cuts.push(CutMode::Partial);
    }
    if !cuts.is_empty() {
        leaves.push(
            proptest::sample::select(cuts)
                .prop_map(DocNode::Cut)
                .boxed(),
        );
    }
    if profile.caps.pulse_standard {
        leaves.push(
            prop_oneof![Just(2u8), Just(5u8)]
                .prop_map(DocNode::Drawer)
                .boxed(),
        );
    }
    let leaf = proptest::strategy::Union::new(leaves);
    let container = leaf.prop_recursive(2, 12, 5, |inner| {
        prop_oneof![
            (style(), proptest::collection::vec(inner.clone(), 1..5))
                .prop_map(|(style, children)| DocNode::Column { style, children }),
            (style(), proptest::collection::vec(inner, 1..5)).prop_map(|(style, children)| {
                DocNode::Row {
                    style,
                    children: row_children(children),
                }
            }),
        ]
    });
    (style(), proptest::collection::vec(container, 1..6))
        .prop_map(|(style, children)| Document::new(DocNode::Column { style, children }.node()))
        .boxed()
}

fn collect_kinds(node: &Node, kinds: &mut BTreeSet<&'static str>) {
    match node {
        Node::Column(container) | Node::Row(container) => {
            for child in &container.children {
                collect_kinds(child, kinds);
            }
        }
        Node::Text(_) => {
            kinds.insert("text");
        }
        Node::Divider(_) => {
            kinds.insert("divider");
        }
        Node::Spacer(_) => {
            kinds.insert("spacer");
        }
        Node::Image(_) => {
            kinds.insert("image");
        }
        Node::Qr(_) => {
            kinds.insert("qr");
        }
        Node::Barcode(_) => {
            kinds.insert("barcode");
        }
        Node::Feed(_) => {
            kinds.insert("feed");
        }
        Node::Cut(_) => {
            kinds.insert("cut");
        }
        Node::Drawer(_) => {
            kinds.insert("drawer");
        }
        _ => {}
    }
}
