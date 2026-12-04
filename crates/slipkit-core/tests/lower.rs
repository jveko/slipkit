//! Lowering documents to protocol-neutral print operations.
#![cfg(feature = "builtin-profiles")]

use slipkit_core::model::{BarcodeKind, CutMode, Ecc, Font, Hri, Style, Text, TextAlign};
use slipkit_core::profile::{self, Capabilities, Media, MediaKind, PrinterFont, Profile, Protocol};
use slipkit_core::protocol::Op;
use slipkit_core::protocol::escpos;
use slipkit_core::{Document, Error, Node, RenderMode, encode, to_ops};

fn tm_t88v() -> Profile {
    profile::by_id("TM-T88V").unwrap()
}

fn document(json: &str) -> Document {
    Document::from_json(json).unwrap()
}

fn ops(json: &str) -> Vec<Op> {
    to_ops(&document(json), &tm_t88v(), RenderMode::Auto).unwrap()
}

fn profile_with(
    caps: Capabilities,
    protocol: Protocol,
    dpi: Option<u16>,
    fonts: Vec<PrinterFont>,
) -> Profile {
    Profile {
        id: "test".into(),
        name: "test".into(),
        vendor: "test".into(),
        notes: String::new(),
        protocol,
        media: Media {
            kind: MediaKind::Roll,
            dpi,
            width_mm: None,
            width_dots: Some(512),
        },
        fonts,
        code_pages: Vec::new(),
        caps,
    }
}

fn motion_units_180() -> Op {
    Op::MotionUnits {
        horizontal: 180,
        vertical: 180,
    }
}

#[test]
fn empty_document_is_init_and_motion_units() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[]}}"#),
        vec![
            Op::Init,
            Op::MotionUnits {
                horizontal: 180,
                vertical: 180
            }
        ]
    );
}

#[test]
fn controls_are_emitted_once_and_gaps_are_chunked() {
    let controls = document(
        r#"{"schema":1,"root":{"type":"column","style":{"padding":600},"children":[
            {"type":"feed","lines":2},
            {"type":"cut","mode":"partial"},
            {"type":"drawer","pin":5}
        ]}}"#,
    );
    assert_eq!(
        to_ops(&controls, &tm_t88v(), RenderMode::Auto).unwrap(),
        vec![
            Op::Init,
            motion_units_180(),
            Op::FeedDots(255),
            Op::FeedDots(255),
            Op::FeedDots(90),
            Op::FeedLines(2),
            Op::FeedLines(3),
            Op::Cut(CutMode::Partial),
            Op::Drawer {
                pin: 5,
                on_ms: 100,
                off_ms: 500,
            },
        ]
    );
}

#[test]
fn feed_zero_is_skipped() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[{"type":"feed","lines":0}]}}"#),
        vec![Op::Init, motion_units_180()]
    );
}

#[test]
fn cut_mode_falls_back_to_what_the_profile_has() {
    let caps = Capabilities {
        cut_partial: true,
        ..Capabilities::default()
    };
    let profile = profile_with(caps, Protocol::EscPos, Some(180), Vec::new());
    let requested = document(r#"{"schema":1,"root":{"type":"cut","mode":"full"}}"#);
    assert_eq!(
        to_ops(&requested, &profile, RenderMode::Auto).unwrap(),
        vec![
            Op::Init,
            motion_units_180(),
            Op::FeedLines(3),
            Op::Cut(CutMode::Partial),
        ]
    );
}

#[test]
fn cut_without_a_cutter_only_feeds() {
    let profile = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let cut = document(r#"{"schema":1,"root":{"type":"cut"}}"#);
    assert_eq!(
        to_ops(&cut, &profile, RenderMode::Auto).unwrap(),
        vec![Op::Init, motion_units_180(), Op::FeedLines(4)]
    );
}

#[test]
fn drawer_without_pulse_is_skipped() {
    let profile = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let drawer = document(r#"{"schema":1,"root":{"type":"drawer","pin":2}}"#);
    assert_eq!(
        to_ops(&drawer, &profile, RenderMode::Auto).unwrap(),
        vec![Op::Init, motion_units_180()]
    );
}

#[test]
fn qr_prints_natively_and_restores_alignment() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"qr","data":"hi","style":{"align_self":"center"}}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::Align(TextAlign::Center),
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::Align(TextAlign::Left),
        ]
    );
}

#[test]
fn qr_on_the_right_emits_align_right_then_left() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"qr","data":"hi","style":{"align_self":"end"}}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::Align(TextAlign::Right),
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::Align(TextAlign::Left),
        ]
    );
}

#[test]
fn qr_on_the_left_emits_no_align() {
    let printed = ops(r#"{"schema":1,"root":{"type":"qr","data":"hi"}}"#);
    assert_eq!(
        printed,
        vec![
            Op::Init,
            motion_units_180(),
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
        ]
    );
    assert!(!printed.iter().any(|op| matches!(op, Op::Align(_))));
}

#[test]
fn qr_is_unsupported_without_the_capability() {
    let generic = profile::by_id("generic-80mm").unwrap();
    assert_eq!(
        unsupported_on(&generic, r#"{"schema":1,"root":{"type":"qr","data":"hi"}}"#),
        "a QR code needs raster output on this printer"
    );
}

#[test]
fn qr_off_grid_is_unsupported() {
    assert_eq!(
        unsupported_message(
            r#"{"schema":1,"root":{"type":"column","style":{"padding":100},"children":[
                {"type":"qr","data":"hi"}
            ]}}"#
        ),
        "a code is not left-, centered or right-aligned on the print grid"
    );
}

#[test]
fn a_code_within_half_a_cell_of_the_edge_is_accepted() {
    // The alignment tolerance is half a Font A cell, 6 dots on the TM-T88V.
    let printed = ops(
        r#"{"schema":1,"root":{"type":"column","style":{"padding":6},"children":[
            {"type":"qr","data":"hi"}
        ]}}"#,
    );
    assert!(printed.iter().any(|op| matches!(op, Op::Qr { .. })));
    assert!(!printed.iter().any(|op| matches!(op, Op::Align(_))));

    assert_eq!(
        unsupported_message(
            r#"{"schema":1,"root":{"type":"column","style":{"padding":7},"children":[
                {"type":"qr","data":"hi"}
            ]}}"#
        ),
        "a code is not left-, centered or right-aligned on the print grid"
    );
}

#[test]
fn barcode_prints_natively() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"barcode","kind":"ean13","data":"4006381333931"}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: "4006381333931".into(),
                height: 80,
                hri: Hri::Below,
            },
        ]
    );
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"barcode","kind":"ean13","data":"4006381333931","height":120}}"#
        ),
        vec![
            Op::Init,
            motion_units_180(),
            Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: "4006381333931".into(),
                height: 120,
                hri: Hri::Below,
            },
        ]
    );
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"barcode","kind":"ean13","data":"400638133393"}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: "400638133393".into(),
                height: 80,
                hri: Hri::Below,
            },
        ]
    );
}

#[test]
fn barcode_at_the_escaped_limit_lowers() {
    // 251 letters plus one brace is 255 bytes after the encoder's escaping.
    let fitting = format!("{}{{", "A".repeat(251));
    // The symbol at the limit is wider than a typical print head, so use a
    // profile whose grid fits it instead of failing on alignment.
    let mut wide = profile_with(
        Capabilities {
            barcode_b: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        vec![PrinterFont {
            index: 0,
            name: "Font A".into(),
            columns: 800,
            cell_width: Some(12),
            cell_height: None,
        }],
    );
    wide.media.width_dots = Some(u16::MAX);
    let printed = to_ops(
        &document(&format!(
            r#"{{"schema":1,"root":{{"type":"barcode","kind":"code128","data":"{fitting}"}}}}"#
        )),
        &wide,
        RenderMode::Auto,
    )
    .expect("a payload on the limit lowers");
    assert!(
        printed
            .iter()
            .any(|op| matches!(op, Op::Barcode { data, .. } if data == &fitting)),
        "expected the barcode at the limit, got {printed:?}"
    );
}

#[test]
fn barcode_without_the_capability_is_unsupported() {
    let printer = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    assert_eq!(
        unsupported_on(
            &printer,
            r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"A"}}"#
        ),
        "a barcode needs raster output on this printer"
    );
}

#[test]
fn image_needs_raster_output() {
    assert_eq!(
        unsupported_message(r#"{"schema":1,"root":{"type":"image","data":"AAAA"}}"#),
        "an image needs raster output"
    );
}

#[test]
fn barcode_wider_than_the_grid_is_unsupported() {
    assert_eq!(
        unsupported_message(
            r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"12345678901234567890"}}"#
        ),
        "a code is not left-, centered or right-aligned on the print grid"
    );
}

#[test]
fn two_codes_or_text_beside_a_code_are_unsupported() {
    assert_eq!(
        unsupported_message(
            r#"{"schema":1,"root":{"type":"row","children":[
                {"type":"qr","data":"hi"},
                {"type":"qr","data":"hi"}
            ]}}"#
        ),
        "a line contains more than one code"
    );
    assert_eq!(
        unsupported_message(
            r#"{"schema":1,"root":{"type":"row","children":[
                {"type":"text","content":"A"},
                {"type":"qr","data":"hi"}
            ]}}"#
        ),
        "a line mixes text with another node kind"
    );
}

#[test]
fn size_is_reset_before_qr() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"A","style":{"size":[2,2]}},
            {"type":"qr","data":"hi"}
        ]}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("A".into()),
            Op::LineFeed,
            Op::Size {
                width: 1,
                height: 1
            },
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn text_around_a_code_band_repeats_only_size() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"A","style":{"size":[2,2]}},
            {"type":"qr","data":"hi"},
            {"type":"text","content":"B","style":{"size":[2,2]}}
        ]}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("A".into()),
            Op::LineFeed,
            Op::Size {
                width: 1,
                height: 1
            },
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn raster_mode_star_and_bad_dpi_are_unsupported() {
    let empty = document(r#"{"schema":1,"root":{"type":"column","children":[]}}"#);

    let raster = to_ops(&empty, &tm_t88v(), RenderMode::Raster).unwrap_err();
    assert!(matches!(raster, Error::Unsupported(message)
            if message == "raster output is not supported"));

    let star = profile_with(
        Capabilities::default(),
        Protocol::StarPrnt,
        Some(180),
        Vec::new(),
    );
    let star_error = to_ops(&empty, &star, RenderMode::Auto).unwrap_err();
    assert!(matches!(star_error, Error::Unsupported(message)
            if message == "StarPRNT is not supported"));

    let bad_dpi = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(300),
        Vec::new(),
    );
    let dpi_error = to_ops(&empty, &bad_dpi, RenderMode::Auto).unwrap_err();
    assert!(matches!(dpi_error, Error::Unsupported(message)
            if message == "printer dpi does not fit the motion-unit command"));
}

#[test]
fn a_document_built_in_code_is_validated_before_lowering() {
    let document = Document::new(Node::Text(Text {
        content: "Hi".into(),
        style: Style {
            size: Some([9, 1]),
            ..Style::default()
        },
    }));
    let error = to_ops(&document, &tm_t88v(), RenderMode::Auto).unwrap_err();
    assert!(matches!(error, Error::Invalid { .. }));
}

/// Runs a document on `printer` and returns its unsupported message.
fn unsupported_on(printer: &Profile, json: &str) -> String {
    match to_ops(&document(json), printer, RenderMode::Auto) {
        Err(Error::Unsupported(message)) => message,
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

/// Runs a document expected to fail and returns its unsupported message.
fn unsupported_message(json: &str) -> String {
    unsupported_on(&tm_t88v(), json)
}

#[test]
fn plain_text_selects_the_page_after_init() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("Hi".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn bold_row_turns_style_off_around_gap_spaces() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"row","style":{"justify":"space-between"},"children":[
            {"type":"text","content":"A","style":{"bold":true}},
            {"type":"text","content":"B"}
        ]}}"#
        ),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Bold(true),
            Op::Text("A".into()),
            Op::Bold(false),
            Op::Text(" ".repeat(40)),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn size_two_sets_line_spacing_and_restores_it() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[2,2]}}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("Hi".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn consecutive_bands_reuse_line_spacing_until_it_changes() {
    let printed = ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi","style":{"size":[2,2]}},
            {"type":"text","content":"Ho"}
        ]}}"#);
    assert_eq!(
        printed,
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("Hi".into()),
            Op::LineFeed,
            Op::LineSpacing(30),
            Op::Size {
                width: 1,
                height: 1
            },
            Op::Text("Ho".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
    let spacings = printed
        .iter()
        .filter(|op| matches!(op, Op::LineSpacing(_)))
        .count();
    assert_eq!(spacings, 2, "each advance change sets the spacing once");
}

#[test]
fn euro_selects_cp1252_and_esc_t_is_emitted() {
    let printer = tm_t88v();
    let printed = to_ops(
        &document(r#"{"schema":1,"root":{"type":"text","content":"€"}}"#),
        &printer,
        RenderMode::Auto,
    )
    .unwrap();
    assert_eq!(printed[2], Op::CodePage(16));

    let bytes = escpos::encode(&printed, &printer).unwrap();
    assert!(
        bytes.windows(3).any(|window| window == [0x1B, 0x74, 0x10]),
        "ESC t 16 selects the page"
    );
    assert!(bytes.contains(&0x80), "euro encodes to CP1252 0x80");
}

#[test]
fn font_switch_reselects_the_code_page() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"A"},
            {"type":"text","content":"B","style":{"font":"b"}}
        ]}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("A".into()),
            Op::LineFeed,
            Op::Font(Font::B),
            Op::CodePage(0),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn same_page_bands_do_not_repeat_esc_t() {
    let printed = ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"A"},
            {"type":"text","content":"B"}
        ]}}"#);
    let pages = printed
        .iter()
        .filter(|op| matches!(op, Op::CodePage(_)))
        .count();
    assert_eq!(pages, 1);
    assert_eq!(
        printed
            .iter()
            .filter(|op| matches!(op, Op::Text(_)))
            .count(),
        2
    );
}

#[test]
fn touching_bands_stay_separate() {
    let printed = ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi","style":{"size":[2,2]}},
            {"type":"text","content":"Ho"}
        ]}}"#);
    let texts: Vec<&str> = printed
        .iter()
        .filter_map(|op| match op {
            Op::Text(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["Hi", "Ho"]);
    assert!(printed.contains(&Op::Size {
        width: 2,
        height: 2
    }));
    assert!(printed.contains(&Op::Size {
        width: 1,
        height: 1
    }));
}

#[test]
fn strictly_overlapping_leaves_share_a_band() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"row","style":{"justify":"space-between"},"children":[
            {"type":"text","content":"A\nB\nC"},
            {"type":"text","content":"Z","style":{"align_self":"end"}}
        ]}}"#
        ),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("A".into()),
            Op::LineFeed,
            Op::Text("B".into()),
            Op::LineFeed,
            Op::Text("C".into()),
            Op::Text(" ".repeat(40)),
            Op::Text("Z".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn spacers_are_ignored_by_banding() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"row","style":{"justify":"space-between"},"children":[
            {"type":"text","content":"A"},
            {"type":"spacer"},
            {"type":"text","content":"B"}
        ]}}"#
        ),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("A".into()),
            Op::Text(" ".repeat(40)),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn overlapping_rows_after_snapping_are_unsupported() {
    assert_eq!(
        unsupported_message(
            r#"{"schema":1,"root":{"type":"row","style":{"justify":"end"},"children":[
                {"type":"text","content":"1234567890123456789012345","style":{"width":300,"flex_shrink":0}},
                {"type":"text","content":"12345678901234567890","style":{"width":300,"flex_shrink":0}}
            ]}}"#
        ),
        "text overlaps after snapping to the cell grid"
    );
}

#[test]
fn divider_fills_its_row() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"divider","char":"="}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("=".repeat(42)),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn text_without_an_encodable_page_is_unsupported() {
    assert_eq!(
        unsupported_message(r#"{"schema":1,"root":{"type":"text","content":"☃"}}"#),
        "text cannot be encoded in any code page of this printer"
    );
}

#[test]
fn font_b_band_uses_the_narrow_cell() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"row","style":{"justify":"space-between","font":"b"},"children":[
            {"type":"text","content":"A"},
            {"type":"text","content":"B"}
        ]}}"#
        ),
        vec![
            Op::Init,
            motion_units_180(),
            Op::Font(Font::B),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("A".into()),
            Op::Text(" ".repeat(54)),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn right_aligned_text_pads_on_the_left() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"text","content":"AB","style":{"width":"12ch","align":"right"}}}"#
        ),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text(" ".repeat(10)),
            Op::Text("AB".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn empty_text_line_emits_only_line_feed() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"text","content":"","style":{"width":600,"align":"right"}}}"#
        ),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn a_line_past_the_right_edge_is_unsupported() {
    let text = "x".repeat(45);
    assert_eq!(
        unsupported_message(&format!(
            r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":600,"wrap":false}}}}}}"#
        )),
        "a text line is wider than the print grid"
    );
}

#[test]
fn a_line_wider_than_its_box_is_unsupported() {
    let text = "x".repeat(20);
    assert_eq!(
        unsupported_message(&format!(
            r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":"12ch","wrap":false}}}}}}"#
        )),
        "a text line is wider than its box"
    );
}

#[test]
fn a_wide_box_with_an_overlong_line_uses_the_box_message() {
    let text = "x".repeat(60);
    assert_eq!(
        unsupported_message(&format!(
            r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":600,"wrap":false}}}}}}"#
        )),
        "a text line is wider than its box"
    );
}

#[test]
fn mixed_character_sizes_are_unsupported() {
    assert_eq!(
        unsupported_message(
            r#"{"schema":1,"root":{"type":"row","children":[
                {"type":"text","content":"A"},
                {"type":"text","content":"B","style":{"size":[2,2]}}
            ]}}"#
        ),
        "a line mixes fonts or character sizes"
    );
}

#[test]
fn an_advance_above_255_motion_units_is_unsupported() {
    let printer = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(180),
        vec![PrinterFont {
            index: 0,
            name: "Font A".into(),
            columns: 42,
            cell_width: None,
            cell_height: Some(40),
        }],
    );
    let text =
        document(r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[8,8]}}}"#);
    match to_ops(&text, &printer, RenderMode::Auto) {
        Err(Error::Unsupported(message)) => {
            assert_eq!(message, "line advance exceeds 255 motion units");
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn complex_script_text_is_unsupported() {
    assert_eq!(
        unsupported_message(r#"{"schema":1,"root":{"type":"text","content":"שלום"}}"#),
        "Hebrew, Arabic and Thai text needs shaped raster output"
    );
}

#[test]
fn arabic_and_thai_text_are_unsupported() {
    for text in ["مرحبا", "สวัสดี"] {
        assert_eq!(
            unsupported_message(&format!(
                r#"{{"schema":1,"root":{{"type":"text","content":"{text}"}}}}"#
            )),
            "Hebrew, Arabic and Thai text needs shaped raster output",
            "expected {text} to be rejected"
        );
    }
}

#[test]
fn line_spacing_is_restored_before_a_feed() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi","style":{"size":[2,2]}},
            {"type":"feed","lines":2}
        ]}}"#),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("Hi".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
            Op::FeedLines(2),
        ]
    );
}

#[test]
fn a_row_rounding_to_the_next_row_carries_the_cursor_forward() {
    let ops = ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"row","style":{"align_items":"end"},"children":[
                {"type":"text","content":"A"},
                {"type":"column","style":{"padding":15},"children":[{"type":"text","content":"B"}]}
            ]},
            {"type":"text","content":"C"},
            {"type":"column","style":{"padding":20},"children":[{"type":"text","content":"D"}]}
        ]}}"#);
    let after_c = ops
        .iter()
        .position(|op| *op == Op::Text("C".into()))
        .expect("C is printed");
    assert!(
        ops[after_c..].windows(2).any(
            |pair| pair.first() == Some(&Op::LineFeed) && pair.get(1) == Some(&Op::FeedDots(5))
        ),
        "the gap to D starts from the cursor, not the band bottom"
    );
    assert!(ops[after_c..].iter().any(|op| *op == Op::Text("D".into())));
}

/// A full TM-T88V receipt with text, a row, a QR code and a barcode.
const FIXTURE: &str = r#"{
    "schema": 1,
    "root": {
        "type": "column",
        "style": { "gap": 8 },
        "children": [
            { "type": "text", "content": "KOPI SENJA", "style": { "size": [2, 2], "bold": true, "align": "center" } },
            { "type": "divider", "char": "=" },
            { "type": "row", "style": { "justify": "space-between" }, "children": [
                { "type": "text", "content": "Latte x2", "style": { "width": "70%" } },
                { "type": "text", "content": "56.000", "style": { "width": "12ch", "align": "right" } }
            ] },
            { "type": "qr", "data": "https://example.com/r/123", "module": 6, "ecc": "m" },
            { "type": "barcode", "kind": "code128", "data": "ABC-123", "height": 80, "hri": "below" },
            { "type": "feed", "lines": 2 },
            { "type": "cut", "mode": "partial" },
            { "type": "drawer", "pin": 2 }
        ]
    }
}"#;

#[test]
fn receipt_fixture_lowers_to_the_hand_derived_operations() {
    assert_eq!(
        ops(FIXTURE),
        vec![
            Op::Init,
            motion_units_180(),
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 1,
                height: 2
            },
            Op::Text(" ".repeat(11)),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Bold(true),
            Op::Text("KOPI SENJA".into()),
            Op::LineFeed,
            Op::FeedDots(8),
            Op::LineSpacing(30),
            Op::Size {
                width: 1,
                height: 1
            },
            Op::Bold(false),
            Op::Text("=".repeat(42)),
            Op::LineFeed,
            Op::FeedDots(8),
            Op::Text("Latte x2".into()),
            Op::Text(" ".repeat(28)),
            Op::Text("56.000".into()),
            Op::LineFeed,
            Op::FeedDots(8),
            Op::Qr {
                data: "https://example.com/r/123".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::FeedDots(8),
            Op::Barcode {
                kind: BarcodeKind::Code128,
                data: "ABC-123".into(),
                height: 80,
                hri: Hri::Below,
            },
            Op::LineSpacingDefault,
            Op::FeedLines(2),
            Op::FeedLines(3),
            Op::Cut(CutMode::Partial),
            Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500,
            },
        ]
    );
}

#[test]
fn receipt_fixture_encodes_and_round_trips() {
    let printed = ops(FIXTURE);
    let printer = tm_t88v();
    let bytes = escpos::encode(&printed, &printer).unwrap();

    assert_eq!(&bytes[..6], &[0x1B, 0x40, 0x1D, 0x50, 0xB4, 0xB4]);
    assert!(bytes.windows(3).any(|window| window == [0x1B, 0x33, 48]));
    let esc_t = bytes
        .windows(2)
        .position(|window| window == [0x1B, 0x74])
        .unwrap();
    let first_text_byte = bytes.iter().position(|&byte| byte == 0x20).unwrap();
    assert!(esc_t < first_text_byte);

    let decoded = escpos::decode(&bytes, &printer);
    assert_eq!(decoded, merge_text(printed));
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

#[test]
fn encode_is_to_ops_then_the_escpos_encoder() {
    let receipt = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let profile = tm_t88v();
    let expected = slipkit_core::protocol::escpos::encode(
        &to_ops(&receipt, &profile, RenderMode::Auto).unwrap(),
        &profile,
    )
    .unwrap();
    assert_eq!(
        encode(&receipt, &profile, RenderMode::Auto).unwrap(),
        expected
    );
    assert!(expected.windows(2).any(|pair| pair == [0x1B, 0x74]));
}

#[test]
fn nfd_text_is_not_native() {
    let mut profile = tm_t88v();
    profile.code_pages = vec![slipkit_core::profile::CodePageSlot {
        slot: 0,
        name: "CP1258".into(),
    }];
    for content in [r"e\u0301", r"cafe\u0301"] {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"text","content":"{content}","style":{{"align":"right"}}}}}}"#
        );
        match to_ops(&document(&json), &profile, RenderMode::Auto) {
            Err(Error::Unsupported(message)) => {
                assert_eq!(message, "text has characters that are not one cell wide");
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }
}

#[test]
fn soft_hyphen_text_is_not_native() {
    assert_eq!(
        unsupported_message(r#"{"schema":1,"root":{"type":"text","content":"a\u00ADb"}}"#),
        "text has characters that are not one cell wide"
    );
}

#[test]
fn nfc_text_stays_native() {
    let ops = ops(r#"{"schema":1,"root":{"type":"text","content":"é"}}"#);
    assert!(ops.iter().any(|op| matches!(op, Op::Text(t) if t == "é")));
}

#[test]
fn a_wide_divider_fill_is_not_native() {
    assert_eq!(
        unsupported_message(r#"{"schema":1,"root":{"type":"divider","char":"漢"}}"#),
        "text has characters that are not one cell wide"
    );
}
