//! Lowering documents to protocol-neutral print operations.
#![cfg(feature = "builtin-profiles")]

use slipkit_core::model::{CutMode, Style, Text};
use slipkit_core::profile::{self, Capabilities, Media, MediaKind, PrinterFont, Profile, Protocol};
use slipkit_core::protocol::Op;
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
        &doc(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#),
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
