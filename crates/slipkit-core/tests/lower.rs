//! Lowering documents to protocol-neutral print operations.
#![cfg(feature = "builtin-profiles")]

use slipkit_core::model::{CutMode, Font, Style, Text};
use slipkit_core::profile::{self, Capabilities, Media, MediaKind, PrinterFont, Profile, Protocol};
use slipkit_core::protocol::Op;
use slipkit_core::protocol::escpos;
use slipkit_core::{Document, Error, Node, RenderMode, to_ops};

fn tm_t88v() -> Profile {
    profile::by_id("TM-T88V").unwrap()
}

fn doc(json: &str) -> Document {
    Document::from_json(json).unwrap()
}

fn ops(json: &str) -> Vec<Op> {
    to_ops(&doc(json), &tm_t88v(), RenderMode::Auto).unwrap()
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

fn init_180() -> Op {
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
    let document = doc(
        r#"{"schema":1,"root":{"type":"column","style":{"padding":600},"children":[
            {"type":"feed","lines":2},
            {"type":"cut","mode":"partial"},
            {"type":"drawer","pin":5}
        ]}}"#,
    );
    assert_eq!(
        to_ops(&document, &tm_t88v(), RenderMode::Auto).unwrap(),
        vec![
            Op::Init,
            init_180(),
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
        vec![Op::Init, init_180()]
    );
}

#[test]
fn cut_mode_falls_back_to_what_the_profile_has() {
    let caps = Capabilities {
        cut_partial: true,
        ..Capabilities::default()
    };
    let profile = profile_with(caps, Protocol::EscPos, Some(180), Vec::new());
    let document = doc(r#"{"schema":1,"root":{"type":"cut","mode":"full"}}"#);
    assert_eq!(
        to_ops(&document, &profile, RenderMode::Auto).unwrap(),
        vec![
            Op::Init,
            init_180(),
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
    let document = doc(r#"{"schema":1,"root":{"type":"cut"}}"#);
    assert_eq!(
        to_ops(&document, &profile, RenderMode::Auto).unwrap(),
        vec![Op::Init, init_180(), Op::FeedLines(4)]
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
    let document = doc(r#"{"schema":1,"root":{"type":"drawer","pin":2}}"#);
    assert_eq!(
        to_ops(&document, &profile, RenderMode::Auto).unwrap(),
        vec![Op::Init, init_180()]
    );
}

#[test]
fn content_is_unsupported() {
    let error = to_ops(
        &doc(r#"{"schema":1,"root":{"type":"qr","data":"x"}}"#),
        &tm_t88v(),
        RenderMode::Auto,
    )
    .unwrap_err();
    assert!(matches!(error, Error::Unsupported(message)
            if message == "printing this node is not supported"));
}

#[test]
fn raster_mode_star_and_bad_dpi_are_unsupported() {
    let empty = doc(r#"{"schema":1,"root":{"type":"column","children":[]}}"#);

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
fn invalid_documents_are_rejected() {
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

/// Runs a document expected to fail and returns its unsupported message.
fn unsupported_message(json: &str) -> String {
    match to_ops(&doc(json), &tm_t88v(), RenderMode::Auto) {
        Err(Error::Unsupported(message)) => message,
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn plain_text_selects_the_page_after_init() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#),
        vec![
            Op::Init,
            init_180(),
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
            init_180(),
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
            init_180(),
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
            init_180(),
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
        &doc(r#"{"schema":1,"root":{"type":"text","content":"€"}}"#),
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
            init_180(),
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
            init_180(),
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
            init_180(),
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
            init_180(),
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
        unsupported_message(r#"{"schema":1,"root":{"type":"text","content":"漢"}}"#),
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
            init_180(),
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
            init_180(),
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
            init_180(),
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
    let document =
        doc(r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[8,8]}}}"#);
    match to_ops(&document, &printer, RenderMode::Auto) {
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
            init_180(),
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
