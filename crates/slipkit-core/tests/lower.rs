//! Lowering documents to protocol-neutral print operations.
#![cfg(feature = "builtin-profiles")]

use core::cell::{Cell, RefCell};

use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle, display_width};
use slipkit_core::model::{
    BarcodeKind, Container, CutMode, Ecc, Font, Hri, Length, Style, Text, TextAlign,
};
use slipkit_core::profile::{
    self, Capabilities, CodePageSlot, Media, MediaKind, PrinterFont, Profile, Protocol,
};
use slipkit_core::protocol::Bitmap;
use slipkit_core::protocol::Op;
use slipkit_core::protocol::escpos;
use slipkit_core::raster::{BandImage, BandPart, RasterError, Rasterize};
use slipkit_core::{
    Document, Error, Node, Options, RenderMode, SubstitutionKind, encode, to_ops, to_ops_with,
};

fn tm_t88v() -> Profile {
    profile::by_id("TM-T88V").unwrap()
}

fn document(json: &str) -> Document {
    Document::from_json(json).unwrap()
}

/// A 100x50 PNG with a height, so an image reaches the band scan.
const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAANUlEQVR42u3WsQ0AMAgEsd9/abIANSLIt4DbSw0UCASyDkkTBAKBQCCQ/xFLBIFAIBDIIeQBbG/nCBAJGWAAAAAASUVORK5CYII=";

fn ops(json: &str) -> Vec<Op> {
    to_ops(
        &document(json),
        &tm_t88v(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap()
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
        aliases: Vec::new(),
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

fn setup() -> Vec<Op> {
    vec![
        Op::Init,
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        motion_units_180(),
    ]
}

fn with_setup(tail: impl IntoIterator<Item = Op>) -> Vec<Op> {
    let mut ops = setup();
    ops.extend(tail);
    ops
}

fn star_setup() -> Vec<Op> {
    vec![
        Op::Init,
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        Op::MotionUnits {
            horizontal: 203,
            vertical: 203,
        },
    ]
}

/// A StarPRNT profile with the capabilities the fallbacks need.
fn star_profile() -> Profile {
    let mut profile = profile_with(
        Capabilities {
            qr: true,
            barcode_b: true,
            bit_image_raster: true,
            cut_partial: true,
            pulse_standard: true,
            max_magnification: 6,
            max_qr_version: 40,
            ..Capabilities::default()
        },
        Protocol::StarPrnt,
        Some(203),
        Vec::new(),
    );
    profile.code_pages = vec![
        CodePageSlot {
            slot: 0,
            name: "Normal".into(),
        },
        CodePageSlot {
            slot: 1,
            name: "CP437".into(),
        },
    ];
    profile
}

/// A rasterizer that counts draws and returns a blank bitmap.
struct Marker {
    draws: Cell<usize>,
}

impl Marker {
    fn new() -> Self {
        Self {
            draws: Cell::new(0),
        }
    }

    fn draws(&self) -> usize {
        self.draws.get()
    }
}

impl TextMeasure for Marker {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        _fit: TextFit,
    ) -> MeasuredText {
        let cell = profile.cell(style.font);
        let char_width = u32::from(cell.width) * u32::from(style.size[0]);
        let lines: Vec<String> = text.split('\n').map(String::from).collect();
        let widest = lines
            .iter()
            .map(|line| display_width(line))
            .max()
            .unwrap_or(0);
        let width = (widest as u32 * char_width).min(u32::from(u16::MAX)) as u16;
        let reserve = cell.height + (cell.height / 12).max(1);
        let line_height = u32::from(reserve) * u32::from(style.size[1]);
        MeasuredText {
            width,
            lines,
            line_height: line_height.min(u32::from(u16::MAX)) as u16,
        }
    }
}

impl Rasterize for Marker {
    fn draw(&self, _profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        self.draws.set(self.draws.get() + 1);
        Ok(Bitmap::new(band.width, band.height).expect("band size"))
    }
}

#[test]
fn empty_document_is_only_the_setup() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[]}}"#),
        setup()
    );
}

#[test]
fn every_stream_resets_to_single_byte_usa_text() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"A"}]}}"#,
    );
    let ops = to_ops(
        &document,
        &tm_t88v(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert_eq!(&ops[..4], &setup()[..]);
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
        to_ops(
            &controls,
            &tm_t88v(),
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        with_setup([
            Op::FeedDots(255),
            Op::FeedDots(255),
            Op::FeedDots(90),
            Op::FeedLines(2),
            Op::Cut(CutMode::Partial),
            Op::Drawer {
                pin: 5,
                on_ms: 100,
                off_ms: 500,
            },
        ])
    );
}

#[test]
fn feed_zero_is_skipped() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[{"type":"feed","lines":0}]}}"#),
        setup()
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
        to_ops(
            &requested,
            &profile,
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        with_setup([Op::FeedLines(3), Op::Cut(CutMode::Partial),])
    );
}

#[test]
fn a_full_cut_on_a_partial_only_printer_prints_partial_and_reports() {
    let doc = document(r#"{"schema":1,"root":{"type":"cut","mode":"full"}}"#);
    let profile = profile::by_id("TM-T88III").unwrap();
    let lowered = slipkit_core::lower(&doc, &profile, &Options::default(), None).unwrap();
    assert!(lowered.ops.contains(&Op::Cut(CutMode::Partial)));
    assert!(!lowered.ops.contains(&Op::Cut(CutMode::Full)));
    assert!(lowered.report.substitutions.iter().any(|s| matches!(
        s.kind,
        SubstitutionKind::CutMode {
            requested: CutMode::Full,
            printed: CutMode::Partial
        }
    )));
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
        to_ops(&cut, &profile, &Options::default().mode(RenderMode::Auto)).unwrap(),
        with_setup([Op::FeedLines(4)])
    );
}

#[test]
fn a_star_cut_does_not_feed_three_lines() {
    let document = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let mut expected = star_setup();
    expected.push(Op::Cut(CutMode::Partial));
    assert_eq!(
        to_ops(
            &document,
            &star_profile(),
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        expected
    );
}

#[test]
fn a_star_cut_without_a_cutter_tears_off() {
    let mut profile = star_profile();
    profile.caps.cut_full = false;
    profile.caps.cut_partial = false;
    profile.caps.tear_bar = true;
    let document = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let mut expected = star_setup();
    expected.push(Op::TearOff);
    assert_eq!(
        to_ops(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        expected
    );
}

#[test]
fn an_escpos_tear_bar_flag_still_feeds() {
    let caps = Capabilities {
        tear_bar: true,
        ..Capabilities::default()
    };
    let profile = profile_with(caps, Protocol::EscPos, Some(180), Vec::new());
    let document = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    assert_eq!(
        to_ops(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        with_setup([Op::FeedLines(4)])
    );
}

#[test]
fn a_star_cut_without_a_tear_bar_only_feeds() {
    let mut profile = star_profile();
    profile.caps.cut_full = false;
    profile.caps.cut_partial = false;
    profile.caps.tear_bar = false;
    let document = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let mut expected = star_setup();
    expected.push(Op::FeedLines(4));
    assert_eq!(
        to_ops(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        expected
    );
}

#[test]
fn a_function_b_profile_prints_no_default_feed() {
    let doc = document(
        r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},{"type":"cut","mode":"partial"}]}}"#,
    );
    let ops = to_ops(&doc, &tm_t88v(), &Options::default()).unwrap();
    assert!(!ops.iter().any(|op| matches!(op, Op::FeedLines(3))));
    assert!(ops.contains(&Op::Cut(CutMode::Partial)));
}

#[test]
fn cut_feed_lines_adds_lines_on_a_function_b_profile() {
    let doc = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let mut options = Options::default();
    options.cut_feed_lines = Some(2);
    let ops = to_ops(&doc, &tm_t88v(), &options).unwrap();
    assert!(ops.contains(&Op::FeedLines(2)));
}

#[test]
fn a_function_a_profile_keeps_three_lines_and_honors_the_option() {
    let profile = profile_with(
        Capabilities {
            cut_partial: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let doc = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    assert!(
        to_ops(&doc, &profile, &Options::default())
            .unwrap()
            .contains(&Op::FeedLines(3))
    );
    let mut options = Options::default();
    options.cut_feed_lines = Some(1);
    assert!(
        to_ops(&doc, &profile, &options)
            .unwrap()
            .contains(&Op::FeedLines(1))
    );
    options.cut_feed_lines = Some(0);
    assert!(
        !to_ops(&doc, &profile, &options)
            .unwrap()
            .iter()
            .any(|op| matches!(op, Op::FeedLines(_)))
    );
}

#[test]
fn star_ignores_the_cut_feed_option() {
    let mut options = Options::default();
    options.cut_feed_lines = Some(2);
    let doc = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let ops = to_ops(&doc, &star_profile(), &options).unwrap();
    assert!(!ops.iter().any(|op| matches!(op, Op::FeedLines(2))));
    assert!(ops.contains(&Op::Cut(CutMode::Partial)));
}

#[test]
fn a_tear_off_ignores_the_cut_feed_option() {
    let mut profile = star_profile();
    profile.caps.cut_full = false;
    profile.caps.cut_partial = false;
    profile.caps.tear_bar = true;
    let mut options = Options::default();
    options.cut_feed_lines = Some(2);
    let doc = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let ops = to_ops(&doc, &profile, &options).unwrap();
    assert!(ops.contains(&Op::TearOff));
    assert!(!ops.iter().any(|op| matches!(op, Op::FeedLines(2))));
}

#[test]
fn a_cutterless_profile_keeps_the_four_line_feed() {
    let profile = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let mut options = Options::default();
    options.cut_feed_lines = Some(2);
    let doc = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let lowered = slipkit_core::lower(&doc, &profile, &options, None).unwrap();
    assert!(lowered.ops.contains(&Op::FeedLines(4)));
    assert!(!lowered.ops.contains(&Op::Cut(CutMode::Partial)));
    assert!(
        lowered
            .report
            .substitutions
            .iter()
            .any(|s| matches!(s.kind, SubstitutionKind::CutAsFeed { lines: 4 }))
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
        to_ops(
            &drawer,
            &profile,
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        setup()
    );
}

#[test]
fn drawer_timings_reach_the_encoder() {
    let doc = document(r#"{"schema":1,"root":{"type":"drawer","pin":5}}"#);
    let profile = profile_with(
        Capabilities {
            pulse_standard: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let mut options = Options::default();
    options.drawer_on_ms = 200;
    options.drawer_off_ms = 400;
    let ops = to_ops(&doc, &profile, &options).unwrap();
    assert!(ops.contains(&Op::Drawer {
        pin: 5,
        on_ms: 200,
        off_ms: 400
    }));
    let bytes = encode(&doc, &profile, &options).unwrap();
    assert!(bytes.windows(5).any(|w| w == [0x1B, 0x70, 1, 100, 200]));
}

#[test]
fn drawer_pulse_bounds_follow_the_protocol() {
    let esc = profile_with(
        Capabilities {
            pulse_standard: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let star = star_profile();
    let doc = document(r#"{"schema":1,"root":{"type":"drawer","pin":2}}"#);
    for (profile, on, ok) in [
        (&esc, 510u16, true),
        (&esc, 512, false),
        (&esc, 0, true),
        (&esc, 101, false),
    ] {
        let mut options = Options::default();
        options.drawer_on_ms = on;
        assert_eq!(to_ops(&doc, profile, &options).is_ok(), ok, "esc {on}");
    }
    for (on, ok) in [
        (10u16, true),
        (1270, true),
        (0, false),
        (1280, false),
        (15, false),
    ] {
        let mut options = Options::default();
        options.drawer_on_ms = on;
        assert_eq!(to_ops(&doc, &star, &options).is_ok(), ok, "star {on}");
    }
}

#[test]
fn the_off_time_is_validated_and_named() {
    let profile = profile_with(
        Capabilities {
            pulse_standard: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let doc = document(r#"{"schema":1,"root":{"type":"drawer"}}"#);
    let mut options = Options::default();
    options.drawer_off_ms = 101;
    let error = to_ops(&doc, &profile, &options).unwrap_err();
    assert_eq!(error.path(), Some("options.drawer_off_ms"));
    assert!(matches!(error, Error::Invalid { .. }));
}

#[test]
fn star_drawer_bytes_follow_the_option() {
    let doc = document(r#"{"schema":1,"root":{"type":"drawer","pin":5}}"#);
    let mut options = Options::default();
    options.drawer_on_ms = 200;
    options.drawer_off_ms = 400;
    let bytes = encode(&doc, &star_profile(), &options).unwrap();
    assert!(bytes.windows(5).any(|w| w == [0x1B, 0x07, 20, 40, 0x1A]));
}

#[test]
fn a_drawer_error_does_not_retry_the_layout() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"row","children":[
            {"type":"text","content":"ร้าน"},
            {"type":"qr","data":"hi","module":6}]},
        {"type":"drawer","pin":2}]}}"#;
    let doc = document(json);
    let profile = profile_with(
        Capabilities {
            qr: true,
            bit_image_raster: true,
            pulse_standard: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    let counter = Counter::new();
    let _ = to_ops_with(&doc, &profile, &Options::default(), &counter).unwrap();
    let once = counter.measures.get();
    let counter = Counter::new();
    let mut options = Options::default();
    options.drawer_on_ms = 101;
    let error = to_ops_with(&doc, &profile, &options, &counter).unwrap_err();
    assert_eq!(error.path(), Some("options.drawer_on_ms"));
    assert_eq!(counter.measures.get(), once);
}

#[test]
fn a_drawer_error_does_not_thin_a_barcode() {
    // The barcode fits at the 3-dot module, but its row is wider than the
    // paper, so the thinning plan names it. The drawer setting fails the pass
    // without a retry, so the layout must not run again for the barcode.
    let drawer = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"drawer","pin":2}]}}"#;
    let with_code = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"drawer","pin":2},
        {"type":"row","children":[
            {"type":"barcode","kind":"code128","data":"ABC"},
            {"type":"text","content":"A","style":{"width":600,"flex_shrink":0}}]}]}}"#;
    let profile = tm_t88v();
    let mut options = Options::default();
    options.drawer_on_ms = 101;
    let count = |json: &str| {
        let counter = Counter::new();
        let error = to_ops_with(&document(json), &profile, &options, &counter).unwrap_err();
        assert_eq!(error.path(), Some("options.drawer_on_ms"), "{json}");
        counter.measures.get()
    };
    assert_eq!(count(with_code), count(drawer));
}

#[test]
fn pulse_bel_is_not_emitted() {
    let profile = profile_with(
        Capabilities {
            pulse_bel: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let doc = document(r#"{"schema":1,"root":{"type":"drawer"}}"#);
    let lowered = slipkit_core::lower(&doc, &profile, &Options::default(), None).unwrap();
    assert!(
        lowered
            .report
            .substitutions
            .iter()
            .any(|s| matches!(s.kind, SubstitutionKind::DrawerDropped))
    );
    let bytes = encode(&doc, &profile, &Options::default()).unwrap();
    assert!(!bytes.contains(&0x07));
}

#[test]
fn an_invalid_pulse_name_the_option_path() {
    let doc = document(r#"{"schema":1,"root":{"type":"drawer"}}"#);
    let profile = profile_with(
        Capabilities {
            pulse_standard: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let mut options = Options::default();
    options.drawer_on_ms = 101;
    let error = to_ops(&doc, &profile, &options).unwrap_err();
    assert_eq!(error.path(), Some("options.drawer_on_ms"));
}

#[test]
fn an_invalid_pulse_setting_is_ignored_without_a_pulse() {
    let doc = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let profile = profile_with(
        Capabilities {
            pulse_standard: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let mut options = Options::default();
    options.drawer_on_ms = 101;
    assert!(to_ops(&doc, &profile, &options).is_ok());
}

#[test]
fn qr_prints_natively_and_restores_alignment() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"qr","data":"hi","style":{"align_self":"center"}}}"#),
        with_setup([
            Op::FeedDots(24),
            Op::Align(TextAlign::Center),
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::Align(TextAlign::Left),
        ])
    );
}

#[test]
fn qr_on_the_right_emits_align_right_then_left() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"qr","data":"hi","style":{"align_self":"end"}}}"#),
        with_setup([
            Op::FeedDots(24),
            Op::Align(TextAlign::Right),
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::Align(TextAlign::Left),
        ])
    );
}

#[test]
fn qr_on_the_left_emits_no_align() {
    let printed = ops(r#"{"schema":1,"root":{"type":"qr","data":"hi"}}"#);
    assert_eq!(
        printed,
        with_setup([
            Op::FeedDots(24),
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
        ])
    );
    assert!(!printed.iter().any(|op| matches!(op, Op::Align(_))));
}

#[test]
fn qr_is_unsupported_without_the_capability() {
    let generic = profile::by_id("generic-80mm").unwrap();
    let error = unsupported_on(&generic, r#"{"schema":1,"root":{"type":"qr","data":"hi"}}"#);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a QR code needs raster output on this printer"
    );
}

#[test]
fn qr_off_grid_is_unsupported() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"column","style":{"padding":100},"children":[
                {"type":"qr","data":"hi"}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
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

    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"column","style":{"padding":7},"children":[
                {"type":"qr","data":"hi"}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "a code is not left-, centered or right-aligned on the print grid"
    );
}

#[test]
fn barcode_prints_natively() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"barcode","kind":"ean13","data":"4006381333931"}}"#),
        with_setup([Op::Barcode {
            kind: BarcodeKind::Ean13,
            data: "4006381333931".into(),
            height: 80,
            hri: Hri::Below,
            module: 3,
        },])
    );
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"barcode","kind":"ean13","data":"4006381333931","height":120}}"#
        ),
        with_setup([Op::Barcode {
            kind: BarcodeKind::Ean13,
            data: "4006381333931".into(),
            height: 120,
            hri: Hri::Below,
            module: 3,
        },])
    );
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"barcode","kind":"ean13","data":"400638133393"}}"#),
        with_setup([Op::Barcode {
            kind: BarcodeKind::Ean13,
            data: "400638133393".into(),
            height: 80,
            hri: Hri::Below,
            module: 3,
        },])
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
        &Options::default().mode(RenderMode::Auto),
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
    let error = unsupported_on(
        &printer,
        r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"A"}}"#,
    );
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode needs raster output on this printer"
    );
}

#[test]
fn a_narrow_code_box_names_the_symbol_and_box_widths() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC","style":{"width":30}}}"#,
    );
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 136 dots wide at the 2-dot module but its box is 30 dots"
    );
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"row","style":{"width":100},"children":[
                {"type":"qr","data":"hi","style":{"flex_shrink":1}}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "a QR code is 126 dots wide at the 6-dot module but its box is 100 dots"
    );
}

#[test]
fn image_needs_raster_output() {
    let error = unsupported_message(r#"{"schema":1,"root":{"type":"image","data":"AAAA"}}"#);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "an image needs raster output");
}

#[test]
fn barcode_wider_than_the_grid_is_unsupported() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABCDEFGHIJKLMNOPQRST"}}"#,
    );
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 510 dots wide at the 2-dot module but the print area is 504 dots wide"
    );
}

#[test]
fn two_codes_or_text_beside_a_code_are_unsupported() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"row","children":[
                {"type":"qr","data":"hi"},
                {"type":"qr","data":"hi"}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(error_reason(&error), "a line contains more than one code");
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"row","children":[
                {"type":"text","content":"A"},
                {"type":"qr","data":"hi"}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "a line mixes text with another node kind"
    );
}

#[test]
fn a_band_with_three_codes_names_the_second_by_top_edge() {
    // Member order by top edge is a, tall, b, so the second code is the tall
    // QR. Document order would name the column's second QR.
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"row","children":[
                {"type":"column","children":[
                    {"type":"qr","data":"a","module":2},
                    {"type":"qr","data":"b","module":2}]},
                {"type":"qr","data":"tall","module":8}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(error_reason(&error), "a line contains more than one code");
}

#[test]
fn a_band_names_the_second_code_by_top_edge_not_document_order() {
    // Bottom alignment puts the taller QR above the shorter one. The top-edge
    // order is the tall QR then the short QR, while document order is the
    // short QR then the tall one. The top-edge second is root.children[0].
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"row","style":{"align_items":"end"},"children":[
                {"type":"qr","data":"a","module":2},
                {"type":"qr","data":"hello","module":8}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(error_reason(&error), "a line contains more than one code");
}

const FALLBACK_CASES: &[(&str, &str)] = &[
    (
        r#"{"schema":1,"root":{"type":"image","data":"AAAA"}}"#,
        "root",
    ),
    (
        r#"{"schema":1,"root":{"type":"text","content":"مرحبا"}}"#,
        "root",
    ),
    (
        r#"{"schema":1,"root":{"type":"text","content":"漢"}}"#,
        "root",
    ),
    (
        r#"{"schema":1,"root":{"type":"divider","char":"م"}}"#,
        "root",
    ),
    (
        r#"{"schema":1,"root":{"type":"divider","char":"Ա"}}"#,
        "root",
    ),
    (
        // The QR's vertical clear space starts it below the barcode, so the
        // second code by top edge is the QR even though the barcode is later
        // in document order.
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"qr","data":"hi"},{"type":"barcode","kind":"code128","data":"ABC"}]}}"#,
        "root.children[0]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"a"},{"type":"qr","data":"hi"}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"a"},
            {"type":"text","content":"b","style":{"size":[2,1]}}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","style":{"justify":"end"},"children":[
            {"type":"text","content":"1234567890123456789012345","style":{"width":300,"flex_shrink":0}},
            {"type":"text","content":"12345678901234567890","style":{"width":300,"flex_shrink":0}}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"a"},{"type":"image","data":"AAAA"}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"a"},{"type":"text","content":"مرحبا"}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"divider","char":"-"},{"type":"divider","char":"م"}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"a"},{"type":"text","content":"漢"}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"divider","char":"-"},{"type":"divider","char":"漢"}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"a"},{"type":"text","content":"b","style":{"font":"b"}}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","style":{"justify":"end"},"children":[
            {"type":"divider","style":{"width":300,"flex_shrink":0}},
            {"type":"divider","style":{"width":300,"flex_shrink":0}}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"divider","char":"-"},{"type":"text","content":"☃"}]}}"#,
        "root.children[1]",
    ),
    (
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"a"},{"type":"text","content":"☃"}]}}"#,
        "root.children[1]",
    ),
    (
        // Bottom alignment puts the taller QR above the smaller one, so the
        // second code by top edge is the first in document order.
        r#"{"schema":1,"root":{"type":"row","style":{"align_items":"end"},"children":[
            {"type":"qr","data":"hi"},{"type":"qr","data":"hello world hello world"}]}}"#,
        "root.children[0]",
    ),
];

#[test]
fn native_fallback_errors_name_the_culprit() {
    for (json, path) in FALLBACK_CASES {
        let error = to_ops(
            &document(json),
            &tm_t88v(),
            &Options::default().mode(RenderMode::Auto),
        )
        .expect_err("the fixture must need raster output");
        assert_eq!(error.path(), Some(*path), "{json}");
    }
}

#[test]
fn a_nested_image_names_the_image() {
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"text","content":"a"}},{{"type":"image","data":"{LOGO}"}}]}}}}"#
    );
    let error = to_ops(
        &document(&json),
        &tm_t88v(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(error_reason(&error), "an image needs raster output");
}

#[test]
fn a_size_over_the_profile_limit_names_the_text() {
    let profile = profile_with(
        Capabilities {
            max_magnification: 1,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    let document =
        document(r#"{"schema":1,"root":{"type":"text","content":"a","style":{"size":[2,1]}}}"#);
    let error = to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "character size needs raster output on this printer"
    );
}

#[test]
fn a_row_over_the_size_limit_names_the_first_text() {
    let profile = profile_with(
        Capabilities {
            max_magnification: 1,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    let document = document(
        r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"a","style":{"size":[2,1]}},
        {"type":"text","content":"b","style":{"size":[2,1]}}]}}"#,
    );
    let error = to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "character size needs raster output on this printer"
    );
}

#[test]
fn a_line_advance_over_255_names_the_band() {
    let mut profile = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    profile.fonts.push(PrinterFont {
        index: 0,
        name: String::from("Font A"),
        columns: 42,
        cell_width: None,
        cell_height: Some(300),
    });
    let single = document(r#"{"schema":1,"root":{"type":"text","content":"a"}}"#);
    let error = to_ops(
        &single,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "line advance exceeds 255 motion units"
    );

    let row = document(
        r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"a"},{"type":"text","content":"b"}]}}"#,
    );
    let error = to_ops(&row, &profile, &Options::default().mode(RenderMode::Auto)).unwrap_err();
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "line advance exceeds 255 motion units"
    );
}

#[test]
fn a_code_page_failure_names_the_text() {
    let profile = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    // profile_with has no code pages; slot 0 falls back to CP437, which has no U+263A mapping here.
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"☺"}}"#);
    let error = to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "text cannot be encoded in any code page of this printer"
    );
}

#[test]
fn a_code_page_failure_skips_an_empty_text() {
    let profile = profile_with(
        Capabilities::default(),
        Protocol::StarPrnt,
        Some(203),
        Vec::new(),
    );
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":""},{"type":"text","content":"a"}]}}"#;
    let error = to_ops(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "text cannot be encoded in any code page of this printer"
    );
}

#[test]
fn a_code_page_failure_names_the_first_bad_text() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"☃"},{"type":"text","content":"☃"}]}}"#;
    let error = to_ops(
        &document(json),
        &tm_t88v(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[0]"));
}

#[test]
fn a_code_page_failure_names_the_band_when_no_page_covers_it() {
    let mut profile = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    profile.code_pages = vec![
        CodePageSlot {
            slot: 0,
            name: String::from("CP437"),
        },
        CodePageSlot {
            slot: 1,
            name: String::from("CP1252"),
        },
        CodePageSlot {
            slot: 2,
            name: String::from("CP866"),
        },
    ];
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"€"},{"type":"text","content":"Привет"}]}}"#;
    let error = to_ops(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "text cannot be encoded in any code page of this printer"
    );
}

#[test]
fn code_fallback_errors_name_the_code() {
    let qr_gap = profile_with(
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    let qr_doc = document(r#"{"schema":1,"root":{"type":"qr","data":"hi"}}"#);
    let error = to_ops(&qr_doc, &qr_gap, &Options::default().mode(RenderMode::Auto)).unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a QR code needs raster output on this printer"
    );

    let star = profile::by_id("TSP100IV").unwrap();
    let module_doc = document(r#"{"schema":1,"root":{"type":"qr","data":"hi","module":10}}"#);
    let error = to_ops(
        &module_doc,
        &star,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "QR module size needs raster output on this printer"
    );

    let mut old_qr = star.clone();
    old_qr.caps.max_qr_version = 1;
    let version_doc =
        document(r#"{"schema":1,"root":{"type":"qr","data":"hello world hello world"}}"#);
    let error = to_ops(
        &version_doc,
        &old_qr,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "QR symbol version needs raster output on this printer"
    );

    let no_barcode = profile_with(
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    let barcode_doc =
        document(r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC"}}"#);
    let error = to_ops(
        &barcode_doc,
        &no_barcode,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode needs raster output on this printer"
    );

    let hri_doc = document(
        r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC","hri":"above"}}"#,
    );
    let error = to_ops(&hri_doc, &star, &Options::default().mode(RenderMode::Auto)).unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "barcode text above the bars needs raster output on this printer"
    );
}

#[test]
fn code_fallback_errors_name_a_nested_code() {
    let qr_gap = profile_with(
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    let row = |child: &str| {
        format!(
            r#"{{"schema":1,"root":{{"type":"row","children":[
                {{"type":"spacer","style":{{"width":8,"flex_shrink":0}}}},{child}]}}}}"#
        )
    };
    let qr_doc = document(&row(r#"{"type":"qr","data":"hi"}"#));
    let error = to_ops(&qr_doc, &qr_gap, &Options::default().mode(RenderMode::Auto)).unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "a QR code needs raster output on this printer"
    );

    let star = profile::by_id("TSP100IV").unwrap();
    let module_doc = document(&row(r#"{"type":"qr","data":"hi","module":10}"#));
    let error = to_ops(
        &module_doc,
        &star,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "QR module size needs raster output on this printer"
    );

    let mut old_qr = star.clone();
    old_qr.caps.max_qr_version = 1;
    let version_doc = document(&row(r#"{"type":"qr","data":"hello world hello world"}"#));
    let error = to_ops(
        &version_doc,
        &old_qr,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "QR symbol version needs raster output on this printer"
    );

    let no_barcode = profile_with(
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(203),
        Vec::new(),
    );
    let barcode_doc = document(&row(r#"{"type":"barcode","kind":"code128","data":"ABC"}"#));
    let error = to_ops(
        &barcode_doc,
        &no_barcode,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "a barcode needs raster output on this printer"
    );

    let hri_doc = document(&row(
        r#"{"type":"barcode","kind":"code128","data":"ABC","hri":"above"}"#,
    ));
    let error = to_ops(&hri_doc, &star, &Options::default().mode(RenderMode::Auto)).unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "barcode text above the bars needs raster output on this printer"
    );
}

#[test]
fn a_code_off_the_alignment_grid_names_the_code() {
    let json = r#"{"schema":1,"root":{"type":"column","style":{"padding":100},"children":[
        {"type":"qr","data":"hi"}]}}"#;
    let error = to_ops(
        &document(json),
        &tm_t88v(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "a code is not left-, centered or right-aligned on the print grid"
    );
}

#[test]
fn size_is_reset_before_qr() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"A","style":{"size":[2,2]}},
            {"type":"qr","data":"hi"}
        ]}}"#),
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("A".into()),
            Op::LineFeed,
            Op::FeedDots(24),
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
        ])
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
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("A".into()),
            Op::LineFeed,
            Op::FeedDots(24),
            Op::Size {
                width: 1,
                height: 1
            },
            Op::Qr {
                data: "hi".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::FeedDots(24),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
    );
}

#[test]
fn raster_mode_and_bad_dpi_are_unsupported() {
    let empty = document(r#"{"schema":1,"root":{"type":"column","children":[]}}"#);

    let raster = to_ops(
        &empty,
        &tm_t88v(),
        &Options::default().mode(RenderMode::Raster),
    )
    .unwrap_err();
    assert!(matches!(raster, Error::Unsupported { reason: message, .. }
            if message == "raster output needs a rasterizer"));

    let bad_dpi = profile_with(
        Capabilities::default(),
        Protocol::EscPos,
        Some(300),
        Vec::new(),
    );
    let dpi_error =
        to_ops(&empty, &bad_dpi, &Options::default().mode(RenderMode::Auto)).unwrap_err();
    assert!(
        matches!(dpi_error, Error::Unsupported { reason: message, .. }
            if message == "printer dpi does not fit the motion-unit command")
    );
}

#[test]
fn star_text_lowers_to_star_ops() {
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    assert_eq!(
        to_ops(
            &document,
            &star_profile(),
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        vec![
            Op::Init,
            Op::KanjiMode(false),
            Op::InternationalCharacterSet(0),
            Op::MotionUnits {
                horizontal: 203,
                vertical: 203,
            },
            Op::CodePage(1),
            Op::LineSpacing(32),
            Op::Text("Hi".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ]
    );
}

#[test]
fn star_profile_without_slot_zero_selects_a_listed_page() {
    let mut profile = star_profile();
    profile.code_pages.retain(|page| page.slot != 0);
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);

    let printed = to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        printed.contains(&Op::CodePage(1)),
        "the listed CP437 page is selected: {printed:?}"
    );
    assert!(
        !printed.contains(&Op::CodePage(0)),
        "slot 0 is not assumed: {printed:?}"
    );

    profile.code_pages.clear();
    match to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err()
    {
        Error::Unsupported {
            path,
            reason: message,
        } => {
            assert_eq!(path.as_deref(), Some("root"));
            assert_eq!(
                message,
                "text cannot be encoded in any code page of this printer"
            );
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn star_size_over_the_profile_limit_falls_back() {
    for (size, json) in [
        (
            "[7,1]",
            r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[7,1]}}}"#,
        ),
        (
            "[1,7]",
            r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[1,7]}}}"#,
        ),
    ] {
        let document = document(json);
        let profile = star_profile();
        match to_ops(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto),
        )
        .unwrap_err()
        {
            Error::Unsupported {
                path,
                reason: message,
            } => {
                assert_eq!(path.as_deref(), Some("root"));
                assert_eq!(
                    message, "character size needs raster output on this printer",
                    "{size}"
                );
            }
            other => panic!("expected an unsupported error for {size}, got {other:?}"),
        }

        let marker = Marker::new();
        let printed = to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto),
            &marker,
        )
        .unwrap();
        assert_eq!(marker.draws(), 1, "{size}");
        assert!(
            printed.iter().any(|op| matches!(op, Op::Raster(_))),
            "{size}"
        );
    }
}

#[test]
fn star_qr_module_over_eight_falls_back() {
    let big = document(r#"{"schema":1,"root":{"type":"qr","data":"hi","module":9}}"#);
    let profile = star_profile();
    match to_ops(&big, &profile, &Options::default().mode(RenderMode::Auto)).unwrap_err() {
        Error::Unsupported {
            path,
            reason: message,
        } => {
            assert_eq!(path.as_deref(), Some("root"));
            assert_eq!(
                message,
                "QR module size needs raster output on this printer"
            );
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }

    let marker = Marker::new();
    let printed = to_ops_with(
        &big,
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &marker,
    )
    .unwrap();
    assert_eq!(marker.draws(), 1);
    assert!(printed.iter().any(|op| matches!(op, Op::Raster(_))));

    let native = document(r#"{"schema":1,"root":{"type":"qr","data":"hi","module":8}}"#);
    let printed = to_ops(
        &native,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        printed
            .iter()
            .any(|op| matches!(op, Op::Qr { module: 8, .. })),
        "module 8 prints natively: {printed:?}"
    );
}

#[test]
fn escpos_qr_module_sixteen_is_native() {
    let profile = profile_with(
        Capabilities {
            qr: true,
            ..Capabilities::default()
        },
        Protocol::EscPos,
        Some(180),
        Vec::new(),
    );
    let document = document(r#"{"schema":1,"root":{"type":"qr","data":"hi","module":16}}"#);
    let printed = to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        printed
            .iter()
            .any(|op| matches!(op, Op::Qr { module: 16, .. })),
        "module 16 prints natively: {printed:?}"
    );
}

#[test]
fn star_sm_l200_qr_version_over_nine_falls_back() {
    let mut profile = star_profile();
    profile.caps.max_qr_version = 9;

    // 230 bytes at ECC L is version 9, the limit.
    let native = document(&format!(
        r#"{{"schema":1,"root":{{"type":"qr","data":"{}","ecc":"l","module":1}}}}"#,
        "A".repeat(230)
    ));
    let printed = to_ops(
        &native,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        printed.iter().any(|op| matches!(op, Op::Qr { .. })),
        "version 9 prints natively: {printed:?}"
    );

    // One more byte needs version 10.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"qr","data":"{}","ecc":"l","module":1}}}}"#,
        "A".repeat(231)
    );
    let document = document(&json);
    match to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err()
    {
        Error::Unsupported {
            path,
            reason: message,
        } => {
            assert_eq!(path.as_deref(), Some("root"));
            assert_eq!(
                message,
                "QR symbol version needs raster output on this printer"
            );
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }

    let marker = Marker::new();
    let printed = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &marker,
    )
    .unwrap();
    assert_eq!(marker.draws(), 1);
    assert!(printed.iter().any(|op| matches!(op, Op::Raster(_))));
}

#[test]
fn star_barcode_text_above_the_bars_falls_back() {
    for hri in ["above", "both"] {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"barcode","kind":"code128","data":"A","hri":"{hri}"}}}}"#
        );
        let document = document(&json);
        let profile = star_profile();
        match to_ops(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto),
        )
        .unwrap_err()
        {
            Error::Unsupported {
                path,
                reason: message,
            } => {
                assert_eq!(path.as_deref(), Some("root"));
                assert_eq!(
                    message, "barcode text above the bars needs raster output on this printer",
                    "{hri}"
                );
            }
            other => panic!("expected an unsupported error for {hri}, got {other:?}"),
        }

        let marker = Marker::new();
        let printed = to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto),
            &marker,
        )
        .unwrap();
        assert_eq!(marker.draws(), 1, "{hri}");
        assert!(
            printed.iter().any(|op| matches!(op, Op::Raster(_))),
            "{hri}"
        );
    }
}

#[test]
fn star_itf_prints_natively() {
    let document = document(r#"{"schema":1,"root":{"type":"barcode","kind":"itf","data":"1234"}}"#);
    assert_eq!(
        to_ops(
            &document,
            &star_profile(),
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
        vec![
            Op::Init,
            Op::KanjiMode(false),
            Op::InternationalCharacterSet(0),
            Op::MotionUnits {
                horizontal: 203,
                vertical: 203,
            },
            Op::Barcode {
                kind: BarcodeKind::Itf,
                data: "1234".into(),
                height: 80,
                hri: Hri::Below,
                module: 3,
            },
        ]
    );
}

#[test]
fn zero_profile_limits_use_the_defaults() {
    let mut profile = star_profile();
    profile.caps.max_magnification = 0;
    profile.caps.max_qr_version = 0;

    // StarPRNT accepts at most 6x, so size 6 prints natively under the default.
    let sized =
        document(r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[6,6]}}}"#);
    let printed = to_ops(&sized, &profile, &Options::default().mode(RenderMode::Auto)).unwrap();
    assert!(
        printed.iter().any(|op| matches!(
            op,
            Op::Size {
                width: 6,
                height: 6
            }
        )),
        "size 6 prints natively: {printed:?}"
    );

    // 231 bytes at ECC L needs version 10, which the default 40 accepts.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"qr","data":"{}","ecc":"l","module":1}}}}"#,
        "A".repeat(231)
    );
    let document = document(&json);
    let printed = to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        printed.iter().any(|op| matches!(op, Op::Qr { .. })),
        "version 10 prints natively: {printed:?}"
    );
}

#[test]
fn star_magnification_is_capped_at_six() {
    for limit in [0, 8] {
        let mut profile = star_profile();
        profile.caps.max_magnification = limit;

        let sized = document(
            r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[7,1]}}}"#,
        );
        match to_ops(&sized, &profile, &Options::default().mode(RenderMode::Auto)).unwrap_err() {
            Error::Unsupported {
                reason: message, ..
            } => {
                assert_eq!(
                    message,
                    "character size needs raster output on this printer"
                )
            }
            other => panic!("expected an unsupported error for limit {limit}, got {other:?}"),
        }

        let marker = Marker::new();
        let printed = to_ops_with(
            &sized,
            &profile,
            &Options::default().mode(RenderMode::Auto),
            &marker,
        )
        .unwrap();
        assert_eq!(marker.draws(), 1, "limit {limit}");
        assert!(
            printed.iter().any(|op| matches!(op, Op::Raster(_))),
            "limit {limit}"
        );
    }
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
    let error = to_ops(
        &document,
        &tm_t88v(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap_err();
    assert!(matches!(error, Error::Invalid { .. }));
}

/// Returns the reason of an unsupported or render error.
fn error_reason(error: &Error) -> &str {
    match error {
        Error::Unsupported { reason, .. } | Error::Render { reason, .. } => reason,
        other => panic!("expected an unsupported or render error, got {other:?}"),
    }
}

/// Runs a document on `printer` and returns its unsupported error.
fn unsupported_on(printer: &Profile, json: &str) -> Error {
    match to_ops(
        &document(json),
        printer,
        &Options::default().mode(RenderMode::Auto),
    ) {
        Err(error @ Error::Unsupported { .. }) => error,
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

/// Runs a document expected to fail and returns its unsupported error.
fn unsupported_message(json: &str) -> Error {
    unsupported_on(&tm_t88v(), json)
}

#[test]
fn plain_text_selects_the_page_after_init() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#),
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("Hi".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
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
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Bold(true),
            Op::Text("A".into()),
            Op::Bold(false),
            Op::Text(" ".repeat(40)),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
    );
}

#[test]
fn size_two_sets_line_spacing_and_restores_it() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[2,2]}}}"#),
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(48),
            Op::Size {
                width: 2,
                height: 2
            },
            Op::Text("Hi".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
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
        with_setup([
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
        ])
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
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert_eq!(printed[4], Op::CodePage(16));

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
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("A".into()),
            Op::LineFeed,
            Op::Font(Font::B),
            Op::CodePage(0),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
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
        with_setup([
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
        ])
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
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("A".into()),
            Op::Text(" ".repeat(40)),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
    );
}

#[test]
fn overlapping_rows_after_snapping_are_unsupported() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"row","style":{"justify":"end"},"children":[
                {"type":"text","content":"1234567890123456789012345","style":{"width":300,"flex_shrink":0}},
                {"type":"text","content":"12345678901234567890","style":{"width":300,"flex_shrink":0}}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "text overlaps after snapping to the cell grid"
    );
}

#[test]
fn divider_fills_its_row() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"divider","char":"="}}"#),
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("=".repeat(42)),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
    );
}

#[test]
fn text_without_an_encodable_page_is_unsupported() {
    let error = unsupported_message(r#"{"schema":1,"root":{"type":"text","content":"☃"}}"#);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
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
        with_setup([
            Op::Font(Font::B),
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text("A".into()),
            Op::Text(" ".repeat(54)),
            Op::Text("B".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
    );
}

#[test]
fn right_aligned_text_pads_on_the_left() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"text","content":"AB","style":{"width":"12ch","align":"right"}}}"#
        ),
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::Text(" ".repeat(10)),
            Op::Text("AB".into()),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
    );
}

#[test]
fn empty_text_line_emits_only_line_feed() {
    assert_eq!(
        ops(
            r#"{"schema":1,"root":{"type":"text","content":"","style":{"width":600,"align":"right"}}}"#
        ),
        with_setup([
            Op::CodePage(0),
            Op::LineSpacing(30),
            Op::LineFeed,
            Op::LineSpacingDefault,
        ])
    );
}

#[test]
fn a_no_break_space_prints_as_itself() {
    let content = "Harga Rp\u{A0}12.500 total";
    let ops = ops(&format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"{content}"}}}}"#
    ));
    assert!(
        ops.iter()
            .any(|op| matches!(op, Op::Text(text) if text == content)),
        "{ops:?}"
    );
}

#[test]
fn an_unbreakable_run_wider_than_its_box_is_unsupported() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"text","content":"a\u00A0b","style":{"width":"2ch"}}}"#,
    );
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "a text line is wider than its box");
}

#[test]
fn a_single_cluster_wider_than_its_box_is_unsupported() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"text","content":"漢","style":{"width":"1ch"}}}"#,
    );
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "a text line is wider than its box");
}

#[test]
fn a_line_past_the_right_edge_is_unsupported() {
    let text = "x".repeat(45);
    let error = unsupported_message(&format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":600,"wrap":false}}}}}}"#
    ));
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a text line is wider than the print grid"
    );
}

#[test]
fn a_line_wider_than_its_box_is_unsupported() {
    let text = "x".repeat(20);
    let error = unsupported_message(&format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":"12ch","wrap":false}}}}}}"#
    ));
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "a text line is wider than its box");
}

#[test]
fn a_wide_box_with_an_overlong_line_uses_the_box_message() {
    let text = "x".repeat(60);
    let error = unsupported_message(&format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":600,"wrap":false}}}}}}"#
    ));
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "a text line is wider than its box");
}

#[test]
fn text_geometry_errors_name_the_nested_node() {
    let text = "x".repeat(20);
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"text","content":"ok"}},
            {{"type":"text","content":"{text}","style":{{"width":"12ch","wrap":false}}}}]}}}}"#
    );
    let error = error_on("TM-T88V", &json);
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(error_reason(&error), "a text line is wider than its box");
}

#[test]
fn code_geometry_errors_name_the_code() {
    let error = error_on(
        "TM-T88V",
        r#"{"schema":1,"root":{"type":"row","style":{"width":100},"children":[
            {"type":"qr","data":"hi","style":{"flex_shrink":1}}]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "a QR code is 126 dots wide at the 6-dot module but its box is 100 dots"
    );
}

#[test]
fn a_shaped_box_past_the_grid_names_the_text() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"spacer","style":{"width":300,"flex_shrink":0}},
        {"type":"text","content":"مرحبا","style":{"width":300,"flex_shrink":0}}]}}"#;
    let error = error_on("TM-T88V", json);
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "a text line is wider than the print grid"
    );
}

#[test]
fn a_page_too_wide_to_draw_names_the_rightmost_node() {
    // In Raster mode the drawing profile has no font columns, so the grid comes
    // from the 65,535-dot width: 65,532 dots, and the canvas rounds to 65,536.
    let profile = Profile {
        media: Media {
            width_dots: Some(65_535),
            ..tm_t88v().media.clone()
        },
        ..tm_t88v()
    };
    let json = r#"{"schema":1,"root":{"type":"text","content":"x","style":{"align":"right"}}}"#;
    let error = to_ops_with(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &Marker::new(),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "the page is too wide to draw");
}

#[test]
fn a_page_too_wide_to_draw_names_the_rightmost_child() {
    let profile = Profile {
        media: Media {
            width_dots: Some(65_535),
            ..tm_t88v().media.clone()
        },
        ..tm_t88v()
    };
    let json = r#"{"schema":1,"root":{"type":"row","style":{"justify":"end"},"children":[
        {"type":"text","content":"A"},
        {"type":"text","content":"B"}]}}"#;
    let error = to_ops_with(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &Marker::new(),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(error_reason(&error), "the page is too wide to draw");
}

#[test]
fn mixed_character_sizes_are_unsupported() {
    let error = unsupported_message(
        r#"{"schema":1,"root":{"type":"row","children":[
                {"type":"text","content":"A"},
                {"type":"text","content":"B","style":{"size":[2,2]}}
            ]}}"#,
    );
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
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
    match to_ops(&text, &printer, &Options::default().mode(RenderMode::Auto)) {
        Err(Error::Unsupported {
            path,
            reason: message,
        }) => {
            assert_eq!(path.as_deref(), Some("root"));
            assert_eq!(message, "line advance exceeds 255 motion units");
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn complex_script_text_is_unsupported() {
    let error = unsupported_message(r#"{"schema":1,"root":{"type":"text","content":"שלום"}}"#);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "text in a script that needs shaping needs raster output"
    );
}

#[test]
fn arabic_and_thai_text_are_unsupported() {
    for text in ["مرحبا", "สวัสดี"] {
        let error = unsupported_message(&format!(
            r#"{{"schema":1,"root":{{"type":"text","content":"{text}"}}}}"#
        ));
        assert_eq!(error.path(), Some("root"));
        assert_eq!(
            error_reason(&error),
            "text in a script that needs shaping needs raster output",
            "expected {text} to be rejected"
        );
    }
}

#[test]
fn a_shaping_divider_fill_needs_raster_output() {
    let error = unsupported_message(r#"{"schema":1,"root":{"type":"divider","char":"م"}}"#);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "text in a script that needs shaping needs raster output"
    );
}

#[test]
fn line_spacing_is_restored_before_a_feed() {
    assert_eq!(
        ops(r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi","style":{"size":[2,2]}},
            {"type":"feed","lines":2}
        ]}}"#),
        with_setup([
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
        ])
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
        with_setup([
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
            Op::FeedDots(32),
            Op::Qr {
                data: "https://example.com/r/123".into(),
                module: 6,
                ecc: Ecc::M,
            },
            Op::FeedDots(32),
            Op::Barcode {
                kind: BarcodeKind::Code128,
                data: "ABC-123".into(),
                height: 80,
                hri: Hri::Below,
                module: 3,
            },
            Op::LineSpacingDefault,
            Op::FeedLines(2),
            Op::Cut(CutMode::Partial),
            Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500,
            },
        ])
    );
}

#[test]
fn receipt_fixture_encodes_and_round_trips() {
    let printed = ops(FIXTURE);
    let printer = tm_t88v();
    let bytes = escpos::encode(&printed, &printer).unwrap();

    assert_eq!(
        &bytes[..11],
        &[
            0x1B, 0x40, 0x1C, 0x2E, 0x1B, 0x52, 0x00, 0x1D, 0x50, 0xB4, 0xB4
        ]
    );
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
        &to_ops(
            &receipt,
            &profile,
            &Options::default().mode(RenderMode::Auto),
        )
        .unwrap(),
        &profile,
    )
    .unwrap();
    assert_eq!(
        encode(
            &receipt,
            &profile,
            &Options::default().mode(RenderMode::Auto)
        )
        .unwrap(),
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
        match to_ops(
            &document(&json),
            &profile,
            &Options::default().mode(RenderMode::Auto),
        ) {
            Err(Error::Unsupported {
                path,
                reason: message,
            }) => {
                assert_eq!(path.as_deref(), Some("root"));
                assert_eq!(message, "text has characters that are not one cell wide");
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }
}

#[test]
fn soft_hyphen_text_is_not_native() {
    let error = unsupported_message(r#"{"schema":1,"root":{"type":"text","content":"a\u00ADb"}}"#);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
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
    let error = unsupported_message(r#"{"schema":1,"root":{"type":"divider","char":"漢"}}"#);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "text has characters that are not one cell wide"
    );
}

#[test]
fn a_single_tall_leaf_lays_out_and_lowers_in_auto() {
    let profile = profile::by_id("generic-80mm").unwrap();
    let body = "x\n".repeat(19_999) + "x";
    let doc = Document::new(Node::Text(Text {
        content: body,
        style: Style::default(),
    }));
    let laid = slipkit_core::layout::layout(&doc, &profile);
    assert_eq!(laid.height, 680_000);
    let ops = to_ops(&doc, &profile, &Options::default().mode(RenderMode::Auto)).unwrap();
    assert_eq!(
        ops.iter().filter(|op| matches!(op, Op::Text(_))).count(),
        20_000
    );
}

#[test]
fn a_layout_past_the_exact_height_limit_is_a_render_error() {
    let children = (0..257)
        .map(|_| {
            Node::Text(Text {
                content: "x".into(),
                style: Style::default(),
            })
        })
        .collect();
    let doc = Document::new(Node::Column(Container {
        style: Style {
            gap: Some(Length::Dots(65_535)),
            ..Default::default()
        },
        children,
    }));
    let profile = profile::by_id("generic-80mm").unwrap();
    match to_ops(&doc, &profile, &Options::default().mode(RenderMode::Auto)) {
        Err(Error::Render { reason, .. }) => {
            assert!(
                reason.starts_with("the document is 16785698 dots tall"),
                "{reason}"
            );
            assert!(reason.ends_with("the limit is 16777216 dots"), "{reason}")
        }
        other => panic!("expected Render, got {other:?}"),
    }
}

#[test]
fn a_narrow_no_break_space_prints_as_a_space() {
    let with_nnbsp = document(
        r#"{"schema":1,"root":{"type":"text","content":"A\u202FB","style":{"wrap":false}}}"#,
    );
    let with_space =
        document(r#"{"schema":1,"root":{"type":"text","content":"A B","style":{"wrap":false}}}"#);
    for id in ["TM-T88V", "TSP100IV"] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(
            encode(
                &with_nnbsp,
                &profile,
                &Options::default().mode(RenderMode::Auto)
            )
            .unwrap(),
            encode(
                &with_space,
                &profile,
                &Options::default().mode(RenderMode::Auto)
            )
            .unwrap(),
            "{id}"
        );
    }
}

#[test]
fn every_substitutable_space_prints_as_a_space() {
    for member in [
        '\u{A0}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}',
        '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{202F}',
        '\u{205F}',
    ] {
        if member == '\u{A0}' {
            continue; // CP437 has a real byte for it; pinned below.
        }
        let with_member = document(&format!(
            r#"{{"schema":1,"root":{{"type":"text","content":"A{member}B","style":{{"wrap":false}}}}}}"#
        ));
        let with_space = document(
            r#"{"schema":1,"root":{"type":"text","content":"A B","style":{"wrap":false}}}"#,
        );
        let profile = profile::by_id("TM-T88V").unwrap();
        assert_eq!(
            encode(
                &with_member,
                &profile,
                &Options::default().mode(RenderMode::Auto)
            )
            .unwrap(),
            encode(
                &with_space,
                &profile,
                &Options::default().mode(RenderMode::Auto)
            )
            .unwrap(),
            "{member:?}"
        );
    }
}

#[test]
fn a_no_break_space_keeps_its_real_byte() {
    let doc = document(
        r#"{"schema":1,"root":{"type":"text","content":"A\u00A0B","style":{"wrap":false}}}"#,
    );
    let words = slipkit_core::to_ops(
        &doc,
        &profile::by_id("TM-T88V").unwrap(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    let bytes =
        slipkit_core::protocol::encode(&words, &profile::by_id("TM-T88V").unwrap()).unwrap();
    assert!(bytes.contains(&0xFF), "CP437 holds U+00A0 at 0xFF");
}

#[test]
fn right_aligned_price_rows_share_the_same_padding() {
    let name = "N".repeat(38);
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"row","children":[
                {{"type":"text","content":"{name}","style":{{"flex_grow":1}}}},
                {{"type":"text","content":"56.000","style":{{"width":"10ch","align":"right"}}}}
            ]}},
            {{"type":"row","style":{{"gap":4}},"children":[
                {{"type":"text","content":"{name}","style":{{"flex_grow":1}}}},
                {{"type":"text","content":"56.000","style":{{"width":"10ch","align":"right"}}}}
            ]}}
        ]}}}}"#
    );
    let profile = profile::by_id("TM-T20III").unwrap();
    let ops = to_ops(
        &document(&json),
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    let mut paddings = Vec::new();
    for (index, op) in ops.iter().enumerate() {
        if op == &Op::Text("56.000".into()) {
            match &ops[index - 1] {
                Op::Text(spaces) => paddings.push(spaces.clone()),
                other => panic!("expected padding before the price, got {other:?}"),
            }
        }
    }
    assert_eq!(paddings.len(), 2, "one price per row");
    assert!(
        paddings.iter().all(|run| run.chars().all(|c| c == ' ')),
        "the padding holds only spaces: {paddings:?}"
    );
    assert_eq!(paddings[0], paddings[1], "one row pads the price less");
}

/// Runs a document on profile `id`, expecting it to fail.
fn error_on(id: &str, json: &str) -> Error {
    let marker = Marker::new();
    to_ops_with(
        &document(json),
        &profile::by_id(id).unwrap(),
        &Options::default().mode(RenderMode::Auto),
        &marker,
    )
    .expect_err("the fixture must fail")
}

fn tsp600_row() -> &'static str {
    r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"barcode","kind":"code128","data":"ABCDEFG1234","hri":"none"},
        {"type":"qr","data":"hi","module":4}]}}"#
}

#[test]
fn a_tsp600_code_and_qr_row_prints_with_a_rasterizer() {
    let marker = Marker::new();
    let ops = to_ops_with(
        &document(tsp600_row()),
        &profile::by_id("TSP600").unwrap(),
        &Options::default().mode(RenderMode::Auto),
        &marker,
    )
    .unwrap();
    assert!(ops.iter().any(|op| matches!(op, Op::Raster(_))));
    assert_eq!(marker.draws(), 1);
    assert_eq!(
        modules_on(
            "TSP600",
            tsp600_row(),
            &Options::default().mode(RenderMode::Auto)
        ),
        [3]
    );
}

#[test]
fn a_code_past_the_paper_names_the_room_left() {
    // The 598/376 shape is a code after an 8-dot spacer; here a one-cell text
    // before the 15 B code gives 400/372 at the 2-dot module.
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"x"},
        {"type":"barcode","kind":"code128","data":"ABCDEFGHIJKLMNO"}]}}"#;
    let error = error_on("POS-5890", json);
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 400 dots wide at the 2-dot module but \
         the paper is 384 dots wide and only 372 dots remain"
    );
}

#[test]
fn a_box_wider_than_the_print_area_names_the_print_area() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ABC","style":{"width":600}}}"#;
    let error = error_on("TSP600", json);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode box is 600 dots wide but the print area is 546 dots wide"
    );
}

#[test]
fn a_row_with_enough_room_keeps_its_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"A"},
        {"type":"qr","data":"hi","module":1}]}}"#;
    let document = document(json);
    let profile = profile::by_id("POS-5890").unwrap();
    // Pass 1 keeps the QR's left clear space: 12 dots of text, then 4 of margin.
    assert_eq!(
        slipkit_core::layout::layout(&document, &profile).leaves[1].x,
        16
    );
    let marker = Marker::new();
    assert!(
        to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto),
            &marker
        )
        .is_ok()
    );
}

#[test]
fn pass_2_is_skipped_without_a_horizontal_margin() {
    struct Counting {
        marker: Marker,
        measures: Cell<usize>,
    }
    impl TextMeasure for Counting {
        fn measure_shaped(
            &self,
            text: &str,
            style: &TextStyle,
            profile: &Profile,
            fit: TextFit,
        ) -> MeasuredText {
            self.measures.set(self.measures.get() + 1);
            self.marker.measure_shaped(text, style, profile, fit)
        }
    }
    impl Rasterize for Counting {
        fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
            self.marker.draw(profile, band)
        }
    }
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"barcode","kind":"code128","data":"ABC"},
        {"type":"text","content":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
         "style":{"wrap":false}}]}}"#;
    let document = document(json);
    let profile = profile::by_id("POS-5890").unwrap();
    let n = {
        let counting = Counting {
            marker: Marker::new(),
            measures: Cell::new(0),
        };
        let _ = slipkit_core::layout::layout_with(&document, &profile, &counting);
        counting.measures.get()
    };
    let counting = Counting {
        marker: Marker::new(),
        measures: Cell::new(0),
    };
    let _ = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &counting,
    );
    assert_eq!(counting.measures.get(), n);
}

#[test]
fn a_code_whose_right_edge_meets_the_paper_prints() {
    // 22 digits make an ITF symbol of exactly 576 dots, the paper width of a
    // 48-column grid.
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"itf",
        "data":"1234567890123456789012"}}"#;
    let marker = Marker::new();
    assert!(
        to_ops_with(
            &document(json),
            &profile::by_id("TM-T20III").unwrap(),
            &Options::default().mode(RenderMode::Auto),
            &marker
        )
        .is_ok()
    );
}

#[test]
fn a_box_exactly_the_print_area_prints() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ABC","style":{"width":576}}}"#;
    let marker = Marker::new();
    assert!(
        to_ops_with(
            &document(json),
            &profile::by_id("TM-T20III").unwrap(),
            &Options::default().mode(RenderMode::Auto),
            &marker
        )
        .is_ok()
    );
}

#[test]
fn a_box_exactly_the_grid_prints() {
    // The 384-dot box equals the 58 mm grid, so neither box check may reject
    // it and the barcode keeps its 3-dot module.
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ABC-123","style":{"width":384}}}"#;
    assert_eq!(
        modules_on("POS-5890", json, &Options::default().mode(RenderMode::Auto)),
        [3]
    );
    assert!(succeeds_on(
        "POS-5890",
        json,
        &Options::default().mode(RenderMode::Auto)
    ));
}

#[test]
fn a_natural_box_wider_than_the_print_area_names_the_print_area() {
    // A 17-character symbol is 549 dots at the 2-dot module, still wider than
    // the 546-dot grid, so it keeps the print-area form.
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code39",
        "data":"ABCDEFGHIJKLMNOPQ"}}"#;
    let error = error_on("TSP600", json);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 549 dots wide at the 2-dot module but the print area is 546 dots wide"
    );
}

struct Record {
    parts: RefCell<Vec<(u8, u16, u16)>>,
    qrs: RefCell<Vec<(u16, u16)>>,
    measures: Cell<usize>,
}

impl Record {
    fn new() -> Self {
        Self {
            parts: RefCell::new(Vec::new()),
            qrs: RefCell::new(Vec::new()),
            measures: Cell::new(0),
        }
    }
}

impl TextMeasure for Record {
    fn measure_shaped(&self, _: &str, _: &TextStyle, _: &Profile, _: TextFit) -> MeasuredText {
        self.measures.set(self.measures.get() + 1);
        MeasuredText {
            width: 0,
            lines: Vec::new(),
            line_height: 0,
        }
    }
}

impl Rasterize for Record {
    fn draw(&self, _: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        for part in band.parts {
            match part {
                BandPart::Barcode {
                    module, x, width, ..
                } => self.parts.borrow_mut().push((*module, *x, *width)),
                BandPart::Qr { x, width, .. } => self.qrs.borrow_mut().push((*x, *width)),
                _ => {}
            }
        }
        Ok(Bitmap::new(band.width, band.height).unwrap())
    }
}

struct Records {
    barcodes: Vec<(u8, u16, u16)>,
    qrs: Vec<(u16, u16)>,
    measures: usize,
}

fn records_on(id: &str, json: &str, options: &Options) -> Records {
    let record = Record::new();
    let document = Document::from_json(json).unwrap();
    let _ = to_ops_with(&document, &profile::by_id(id).unwrap(), options, &record);
    Records {
        barcodes: record.parts.borrow().clone(),
        qrs: record.qrs.borrow().clone(),
        measures: record.measures.get(),
    }
}

fn modules_on(id: &str, json: &str, options: &Options) -> Vec<u8> {
    records_on(id, json, options)
        .barcodes
        .into_iter()
        .map(|(m, _, _)| m)
        .collect()
}

fn succeeds_on(id: &str, json: &str, options: &Options) -> bool {
    let document = Document::from_json(json).unwrap();
    to_ops_with(
        &document,
        &profile::by_id(id).unwrap(),
        options,
        &Record::new(),
    )
    .is_ok()
}

fn receipt_row_shapes() -> [(&'static str, &'static str); 4] {
    [
        (
            "qr, text and a timestamp",
            r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
            {"type":"qr","data":"https://example.com/r/123","module":6},
            {"type":"text","content":"Table 7"},
            {"type":"text","content":"07/12/2026 19:42"}]}}"#,
        ),
        (
            "qr and a barcode",
            r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
            {"type":"qr","data":"https://example.com/r/123","module":6},
            {"type":"barcode","kind":"code128","data":"ORD000123"}]}}"#,
        ),
        (
            "ean and a price",
            r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
            {"type":"barcode","kind":"ean13","data":"5901234123457"},
            {"type":"text","content":"Price 56.000"}]}}"#,
        ),
        (
            "a code after an inverted pair",
            r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"██","style":{"invert":true}},
            {"type":"barcode","kind":"code128","data":"ABC-123","hri":"none"}]}}"#,
        ),
    ]
}

fn native_module(id: &str, json: &str) -> u8 {
    let document = Document::from_json(json).unwrap();
    to_ops(
        &document,
        &profile::by_id(id).unwrap(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap()
    .iter()
    .find_map(|op| match op {
        Op::Barcode { module, .. } => Some(*module),
        _ => None,
    })
    .expect("a native barcode")
}

#[test]
fn abc_alone_stays_three() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"barcode","kind":"code128","data":"ABC-123"}]}}"#;
    assert_eq!(native_module("TM-T88V", json), 3);
}

#[test]
fn a_thin_code_prints_natively_at_two() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"barcode","kind":"code128","data":"ABCDEFGHIJKLMN"}]}}"#;
    assert_eq!(native_module("TM-T88V", json), 2);
}

#[test]
fn ord_alone_drops_to_two() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"barcode","kind":"code128","data":"ORD000123"}]}}"#;
    assert_eq!(
        modules_on("POS-5890", json, &Options::default().mode(RenderMode::Auto)),
        [2]
    );
}

#[test]
fn a_narrow_box_names_the_module_and_box() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ORD000123","style":{"width":30}}}"#;
    let error = error_on("POS-5890", json);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 268 dots wide at the 2-dot module but its box is 30 dots"
    );
}

#[test]
fn a_code_past_the_paper_names_the_module() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ABCDEFGHIJKLMNO"}}"#;
    let error = error_on("POS-5890", json);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 400 dots wide at the 2-dot module but the paper is 384 dots wide"
    );
}

#[test]
fn a_code_after_a_spacer_names_the_room() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"spacer","style":{"width":8,"flex_shrink":0}},
        {"type":"barcode","kind":"code128","data":"ABCDEFGHIJKLMNOPQRSTUVWX"}]}}"#;
    let error = error_on("POS-5890", json);
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 598 dots wide at the 2-dot module but \
         the paper is 384 dots wide and only 376 dots remain"
    );
}

#[test]
fn a_row_fails_every_pass() {
    let json = r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
        {"type":"qr","data":"hi","module":6},
        {"type":"barcode","kind":"code128","data":"ABCDEFGHIJKLMNOPQRSTUVWX"}]}}"#;
    let error = error_on("POS-5890", json);
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 598 dots wide at the 2-dot module but \
         the paper is 384 dots wide and only 250 dots remain"
    );
}

fn thai_fit_row() -> &'static str {
    r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"row","children":[
            {"type":"barcode","kind":"code128","data":"ABC-123"},
            {"type":"text","content":"ABCD","style":{"wrap":false}}]},
        {"type":"text","content":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
         "style":{"wrap":false}}]}}"#
}

struct Counter {
    marker: Marker,
    measures: Cell<usize>,
}

impl Counter {
    fn new() -> Self {
        Self {
            marker: Marker::new(),
            measures: Cell::new(0),
        }
    }
}

impl TextMeasure for Counter {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText {
        self.measures.set(self.measures.get() + 1);
        self.marker.measure_shaped(text, style, profile, fit)
    }
}

impl Rasterize for Counter {
    fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        self.marker.draw(profile, band)
    }
}

#[test]
fn pass_3_is_skipped_without_an_affected_code() {
    let document = document(thai_fit_row());
    let profile = profile::by_id("POS-5890").unwrap();
    let counter = Counter::new();
    let _ = slipkit_core::layout::layout_with(&document, &profile, &counter);
    let n = counter.measures.get();
    assert_eq!(n, 4);
    let records = records_on(
        "POS-5890",
        thai_fit_row(),
        &Options::default().mode(RenderMode::Auto),
    );
    assert_eq!(records.measures, 2 * n);
    assert!(!succeeds_on(
        "POS-5890",
        thai_fit_row(),
        &Options::default().mode(RenderMode::Auto)
    ));
}

#[test]
fn a_qr_and_code_row_drops_the_code() {
    let json = r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
        {"type":"qr","data":"hi","module":6},
        {"type":"barcode","kind":"code128","data":"ABC-123"}]}}"#;
    for id in ["POS-5890", "mPOP"] {
        for mode in [RenderMode::Auto, RenderMode::Raster] {
            let records = records_on(id, json, &Options::default().mode(mode));
            assert_eq!(records.barcodes, [(2, 134, 224)], "{id} {mode:?}");
            assert_eq!(records.qrs, [(0, 126)], "{id} {mode:?}");
        }
    }
}

#[test]
fn a_padded_code_drops() {
    let json = r#"{"schema":1,"root":{"type":"column","style":{"padding":16},"children":[
        {"type":"barcode","kind":"code128","data":"ABCDEFGH"}]}}"#;
    assert_eq!(
        records_on("POS-5890", json, &Options::default().mode(RenderMode::Auto)).barcodes,
        [(2, 16, 246)]
    );
}

#[test]
fn a_code_before_or_after_an_overflowing_text_drops() {
    for json in [
        r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
            {"type":"barcode","kind":"code128","data":"ABC-123"},
            {"type":"text","content":"56.000"}]}}"#,
        r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
            {"type":"text","content":"56.000"},
            {"type":"barcode","kind":"code128","data":"ABC-123"}]}}"#,
    ] {
        assert_eq!(
            modules_on("POS-5890", json, &Options::default().mode(RenderMode::Auto)),
            [2]
        );
    }
}

#[test]
fn a_nested_shape_drops() {
    let forward = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"column","children":[{"type":"qr","data":"hi","module":6}]},
        {"type":"column","children":[
            {"type":"barcode","kind":"code128","data":"ABC-123"}]}]}}"#;
    let reverse = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"column","children":[
            {"type":"barcode","kind":"code128","data":"ABC-123"}]},
        {"type":"column","children":[{"type":"qr","data":"hi","module":6}]}]}}"#;
    let pos = profile::by_id("POS-5890").unwrap();
    // The all-3-dot layout keeps the QR's clear space from the quiet pass.
    let forward_document = document(forward);
    let laid = slipkit_core::layout::layout(&forward_document, &pos);
    assert_eq!(
        (laid.leaves[1].x, laid.leaves[1].width),
        (126 + 24 + 30, 336)
    );
    assert_eq!(laid.leaves[1].barcode_module, Some(3));
    assert_eq!(
        modules_on(
            "POS-5890",
            forward,
            &Options::default().mode(RenderMode::Auto)
        ),
        [2]
    );
    let reverse_document = document(reverse);
    let laid = slipkit_core::layout::layout(&reverse_document, &pos);
    assert_eq!((laid.leaves[0].x, laid.leaves[0].width), (0, 336));
    assert_eq!(laid.leaves[1].x, 336 + 30 + 24);
    assert_eq!(
        modules_on(
            "POS-5890",
            reverse,
            &Options::default().mode(RenderMode::Auto)
        ),
        [2]
    );
}

#[test]
fn a_code_in_an_inner_row_drops_for_a_sibling_of_the_outer_row() {
    // The overflowing text is a child of the outer row, not the code's
    // nearest row, so every row ancestor must be checked.
    let json = r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
        {"type":"row","children":[
            {"type":"barcode","kind":"code128","data":"ABC-123"},
            {"type":"text","content":"x"}]},
        {"type":"text","content":"56.000"}]}}"#;
    assert_eq!(
        modules_on("POS-5890", json, &Options::default().mode(RenderMode::Auto)),
        [2]
    );
}

#[test]
fn a_code_alignment_box_stays() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"spacer","style":{"width":100}},
        {"type":"barcode","kind":"code128","data":"ABC"}]}}"#;
    match to_ops(
        &document(json),
        &profile::by_id("TM-T20III").unwrap(),
        &Options::default().mode(RenderMode::Auto),
    ) {
        Err(Error::Unsupported {
            path,
            reason: message,
        }) => {
            assert_eq!(path.as_deref(), Some("root.children[1]"));
            assert_eq!(
                message,
                "a code is not left-, centered or right-aligned on the print grid"
            );
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn a_code_ending_at_the_paper_prints() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"1234567890123456789012345678901234567890123456"}}"#;
    assert_eq!(
        modules_on(
            "generic-80mm",
            json,
            &Options::default().mode(RenderMode::Auto)
        ),
        [2]
    );
    assert!(succeeds_on(
        "generic-80mm",
        json,
        &Options::default().mode(RenderMode::Auto)
    ));
}

#[test]
fn a_row_qr_barcode_tsp600_has_three() {
    let json = r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
        {"type":"qr","data":"https://example.com/r/123","module":6},
        {"type":"barcode","kind":"code128","data":"ORD000123","height":80,
         "hri":"below"}]}}"#;
    for id in ["TSP600", "P822D"] {
        assert!(
            succeeds_on(id, json, &Options::default().mode(RenderMode::Auto)),
            "{id}"
        );
        let records = records_on(id, json, &Options::default().mode(RenderMode::Auto));
        assert_eq!(records.barcodes, [(3, 158, 402)], "{id}");
        assert_eq!(records.qrs, [(0, 150)], "{id}");
    }
    let tsp600_document = document(json);
    let laid = slipkit_core::layout::layout(&tsp600_document, &profile::by_id("TSP600").unwrap());
    assert_eq!((laid.leaves[1].x, laid.leaves[1].width), (212, 402));
}

#[test]
fn receipt_row_shapes_print_at_their_native_widths() {
    let rows = receipt_row_shapes();
    let records = records_on(
        "POS-5890",
        rows[0].1,
        &Options::default().mode(RenderMode::Auto),
    );
    assert_eq!(records.qrs, [(0, 150)]);
    assert!(records.barcodes.is_empty());
    assert!(succeeds_on(
        "POS-5890",
        rows[0].1,
        &Options::default().mode(RenderMode::Auto)
    ));
    assert_eq!(
        records_on(
            "POS-5890",
            rows[2].1,
            &Options::default().mode(RenderMode::Auto)
        )
        .barcodes,
        [(3, 0, 285)]
    );
    assert_eq!(
        records_on(
            "POS-5890",
            rows[3].1,
            &Options::default().mode(RenderMode::Auto)
        )
        .barcodes,
        [(3, 24, 336)]
    );
    for id in ["TSP600", "P822D"] {
        for (name, json) in rows {
            assert!(
                succeeds_on(id, json, &Options::default().mode(RenderMode::Auto)),
                "{id}: {name}"
            );
        }
        assert_eq!(
            records_on(id, rows[1].1, &Options::default().mode(RenderMode::Auto)).barcodes,
            [(3, 158, 402)],
            "{id}"
        );
    }
    assert_eq!(
        records_on(
            "TSP600",
            rows[3].1,
            &Options::default().mode(RenderMode::Auto)
        )
        .barcodes,
        [(3, 56, 336)]
    );
}

#[test]
fn a_shaped_row_prints_via_pass_three() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"row","style":{"gap":8},"children":[
            {"type":"qr","data":"hi","module":6},
            {"type":"barcode","kind":"code128","data":"ABCDEFGH"}]}]}}"#;
    let document = document(json);
    let profile = profile::by_id("POS-5890").unwrap();
    let counter = Counter::new();
    let _ = slipkit_core::layout::layout_with(&document, &profile, &counter);
    let n = counter.measures.get();
    assert_eq!(n, 4);
    let counter = Counter::new();
    assert!(
        to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto),
            &counter
        )
        .is_ok()
    );
    assert_eq!(counter.measures.get(), 3 * n);
}

#[test]
fn pass_3_ignores_a_column_overflow() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"spacer","style":{"width":400}},
        {"type":"barcode","kind":"code128","data":"ABC-123"},
        {"type":"text","content":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
         "style":{"wrap":false}}]}}"#;
    let document = document(json);
    let profile = profile::by_id("POS-5890").unwrap();
    let counter = Counter::new();
    let _ = slipkit_core::layout::layout_with(&document, &profile, &counter);
    let n = counter.measures.get();
    assert_eq!(n, 4);
    let records = records_on("POS-5890", json, &Options::default().mode(RenderMode::Auto));
    assert_eq!(records.measures, n);
    assert!(!succeeds_on(
        "POS-5890",
        json,
        &Options::default().mode(RenderMode::Auto)
    ));
}

#[test]
fn a_code_wider_than_the_grid_drops_to_two() {
    // TSP600's grid is 546 dots and its paper 576: the 14-character symbol is
    // 567 dots at 3 and 378 at 2, so it thins to the 2-dot module to fit.
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ABCDEFGHIJKLMN"}}"#;
    for id in ["TSP600", "P822D"] {
        assert_eq!(native_module(id, json), 2, "{id}");
    }
}

#[test]
fn an_explicit_box_wider_than_the_grid_stays_an_error() {
    // An explicit box wider than the print area is a box error, not a trigger
    // for a smaller module.
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ABCDEFGHIJKLMN","style":{"width":567}}}"#;
    let error = error_on("TSP600", json);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode box is 567 dots wide but the print area is 546 dots wide"
    );
}

#[test]
fn default_options_are_auto() {
    let options: Options = serde_json::from_str("{}").unwrap();
    assert_eq!(options, Options::default());
    assert_eq!(options.mode, RenderMode::Auto);
}

#[test]
fn options_read_the_mode_and_reject_unknown_fields() {
    let options: Options = serde_json::from_str(r#"{"mode":"native"}"#).unwrap();
    assert_eq!(options.mode, RenderMode::Native);
    assert!(serde_json::from_str::<Options>(r#"{"mode":"fast"}"#).is_err());
    assert!(serde_json::from_str::<Options>(r#"{"modex":"auto"}"#).is_err());
}

#[test]
fn options_round_trip_through_json() {
    let options = Options::default().mode(RenderMode::Raster);
    let json = serde_json::to_string(&options).unwrap();
    assert_eq!(
        json,
        r#"{"mode":"raster","drawer_on_ms":100,"drawer_off_ms":500}"#
    );
    assert_eq!(Options::from_json(&json).unwrap(), options);

    let json = serde_json::to_string(&Options::default()).unwrap();
    assert!(!json.contains("cut_feed_lines"), "{json}");
    assert!(!json.contains("null"), "{json}");

    let mut options = Options::default();
    options.cut_feed_lines = Some(0);
    let json = serde_json::to_string(&options).unwrap();
    assert!(json.contains(r#""cut_feed_lines":0"#), "{json}");
}

#[test]
fn from_json_accepts_only_an_object() {
    for json in ["[]", r#"["native"]"#, r#""auto""#, "null", "1"] {
        assert!(
            matches!(Options::from_json(json), Err(Error::Json(_))),
            "{json} must be rejected"
        );
    }
    assert_eq!(Options::from_json("{}").unwrap(), Options::default());
}

#[test]
fn from_json_rejects_duplicate_keys() {
    // The derived deserializer rejects a repeated field, and from_json reads
    // the same text once the object check passes.
    assert!(matches!(
        Options::from_json(r#"{"mode":"auto","mode":"native"}"#),
        Err(Error::Json(_))
    ));
}

#[test]
fn a_non_object_options_input_names_the_expected_object() {
    let error = Options::from_json("[]").unwrap_err();
    assert_eq!(
        error.to_string(),
        "invalid JSON: invalid type: a value that is not a JSON object, \
         expected a JSON object of options"
    );
}

#[test]
fn a_native_code_misaligned_by_clear_space_fails_without_a_retry() {
    // The divider fills the row and the QR sits at its right edge with 32
    // dots of clear space, which is off the alignment grid. Dropping the clear
    // space would align the code and print it, but a Native fallback does not
    // retry.
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"row","children":[
            {"type":"spacer"},{"type":"divider"},
            {"type":"qr","data":"https://example.com/671","module":8}]}]}}"#;
    let error = to_ops(
        &document(json),
        &tm_t88v(),
        &Options::default().mode(RenderMode::Native),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root.children[0].children[2]"));
    assert_eq!(
        error_reason(&error),
        "a code is not left-, centered or right-aligned on the print grid"
    );
}

#[test]
fn native_mode_names_the_same_culprit_with_and_without_a_rasterizer() {
    let marker = Marker::new();
    for (json, expected) in FALLBACK_CASES {
        let document = document(json);
        let native = Options::default().mode(RenderMode::Native);
        let with = to_ops_with(&document, &tm_t88v(), &native, &marker).unwrap_err();
        let without = to_ops(&document, &tm_t88v(), &native).unwrap_err();
        assert_eq!(with.path(), Some(*expected), "{json}");
        assert_eq!(with.path(), without.path(), "{json}");
        assert_eq!(with.to_string(), without.to_string(), "{json}");
    }
}

#[test]
fn native_mode_prints_a_native_document_like_auto() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let auto = to_ops(&document(json), &tm_t88v(), &Options::default()).unwrap();
    let native = to_ops(
        &document(json),
        &tm_t88v(),
        &Options::default().mode(RenderMode::Native),
    )
    .unwrap();
    assert_eq!(auto, native);
}
