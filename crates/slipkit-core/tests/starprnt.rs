//! End-to-end encoding of documents for StarPRNT profiles.
#![cfg(feature = "builtin-profiles")]

use slipkit_core::model::{BarcodeKind, CutMode, TextAlign};
use slipkit_core::profile::{self, Capabilities, Media, MediaKind, Profile, Protocol};
use slipkit_core::protocol;
use slipkit_core::protocol::{Bitmap, Op};
use slipkit_core::{Document, Error, Options, RenderMode, encode, to_ops};

fn tsp100iv() -> Profile {
    profile::by_id("TSP100IV").unwrap()
}

fn sm_l200() -> Profile {
    profile::by_id("SM-L200").unwrap()
}

fn document(json: &str) -> Document {
    Document::from_json(json).unwrap()
}

/// A hand-made ESC/POS profile with the same 576-dot, 203 dpi media as a
/// TSP100IV, so shared behavior compares like with like.
fn escpos_80mm() -> Profile {
    Profile {
        id: "test-escpos".into(),
        name: "Test ESC/POS".into(),
        vendor: "Test".into(),
        notes: String::new(),
        aliases: Vec::new(),
        protocol: Protocol::EscPos,
        media: Media {
            kind: MediaKind::Roll,
            dpi: Some(203),
            width_mm: None,
            width_dots: Some(576),
        },
        fonts: Vec::new(),
        code_pages: Vec::new(),
        caps: Capabilities {
            barcode_b: true,
            ..Capabilities::default()
        },
    }
}

#[test]
fn a_star_document_encodes_to_star_bytes() {
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let bytes = encode(
        &document,
        &tsp100iv(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        bytes.starts_with(&[0x1B, 0x40, 0x1B, 0x7A, 0x01]),
        "{bytes:02X?}"
    );
    assert!(
        bytes
            .windows(4)
            .any(|window| window == [0x1B, 0x1D, 0x74, 0x01]),
        "{bytes:02X?}"
    );
}

#[test]
fn euro_selects_cp1252_slot_32() {
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"€"}}"#);
    let profile = tsp100iv();
    let ops = to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(ops.contains(&Op::CodePage(32)), "{ops:?}");

    let bytes = encode(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        bytes
            .windows(4)
            .any(|window| window == [0x1B, 0x1D, 0x74, 0x20]),
        "{bytes:02X?}"
    );
}

#[test]
fn a_star_profile_at_300_dpi_is_unsupported() {
    let mut profile = tsp100iv();
    profile.media.dpi = Some(300);
    match slipkit_core::protocol::encode(&[Op::Init], &profile) {
        Err(Error::Unsupported {
            reason: message, ..
        }) => {
            assert_eq!(message, "StarPRNT needs 203 dpi, got 300");
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn native_qr_and_ean13_lower_on_a_star_profile() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","style":{"align_items":"center"},"children":[
            {"type":"qr","data":"hi"},
            {"type":"barcode","kind":"ean13","data":"590123412345"}
        ]}}"#,
    );
    let ops = to_ops(
        &document,
        &tsp100iv(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        ops.windows(2)
            .any(|pair| matches!(pair, [Op::Align(TextAlign::Center), Op::Qr { .. }])),
        "{ops:?}"
    );
    assert!(
        ops.windows(2).any(|pair| matches!(
            pair,
            [
                Op::Align(TextAlign::Center),
                Op::Barcode {
                    kind: BarcodeKind::Ean13,
                    ..
                }
            ]
        )),
        "{ops:?}"
    );
}

#[test]
fn a_full_cut_on_tsp100iv_falls_back_to_partial() {
    let document = document(r#"{"schema":1,"root":{"type":"cut","mode":"full"}}"#);
    let ops = to_ops(
        &document,
        &tsp100iv(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(ops.ends_with(&[Op::Cut(CutMode::Partial)]), "{ops:?}");
    assert!(!ops.contains(&Op::FeedLines(3)), "{ops:?}");
}

#[test]
fn a_cut_on_sm_l200_feeds_to_the_tear_bar() {
    let document = document(r#"{"schema":1,"root":{"type":"cut","mode":"partial"}}"#);
    let ops = to_ops(
        &document,
        &sm_l200(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(ops.ends_with(&[Op::TearOff]), "{ops:?}");
    assert!(!ops.iter().any(|op| matches!(op, Op::Cut(_))), "{ops:?}");
    assert!(!ops.contains(&Op::FeedLines(4)), "{ops:?}");
}

#[test]
fn a_tear_off_on_sm_l200_emits_its_bytes() {
    assert_eq!(
        protocol::encode(&[Op::TearOff], &profile::by_id("SM-L200").unwrap()).unwrap(),
        [0x1B, 0x64, 0x74]
    );
}

#[test]
fn a_cut_on_a_star_model_without_a_cutter_is_unsupported() {
    let profile = profile::by_id("SM-L200").unwrap();
    match protocol::encode(&[Op::Cut(CutMode::Partial)], &profile) {
        Err(Error::Unsupported { reason, .. }) => assert_eq!(reason, "Partial cut on SM-L200"),
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn a_drawer_on_sm_l200_is_skipped_and_on_tsp100iv_is_emitted() {
    let document = document(r#"{"schema":1,"root":{"type":"drawer"}}"#);

    let star = to_ops(
        &document,
        &tsp100iv(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        star.iter().any(|op| matches!(
            op,
            Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500
            }
        )),
        "{star:?}"
    );

    let mobile = to_ops(
        &document,
        &sm_l200(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(
        !mobile.iter().any(|op| matches!(op, Op::Drawer { .. })),
        "{mobile:?}"
    );
}

#[test]
fn the_added_star_profiles_pin_their_cut_and_drawer_bytes() {
    for id in ["mC-Print2", "TSP100IV-58", "mC-Print3-58", "BSC10II"] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(
            protocol::encode(&[Op::Cut(CutMode::Partial)], &profile).unwrap(),
            [0x1B, 0x64, 0x03],
            "{id}"
        );
    }
    let bsc = profile::by_id("BSC10II").unwrap();
    assert_eq!(
        protocol::encode(
            &[Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500
            }],
            &bsc
        )
        .unwrap(),
        [0x1B, 0x07, 0x0A, 0x32, 0x07],
        "BSC10II"
    );
}

#[test]
fn an_invalid_barcode_is_rejected_before_encoding() {
    let error = Document::from_json(
        r#"{"schema":1,"root":{"type":"barcode","kind":"ean13","data":"5901234123456"}}"#,
    )
    .unwrap_err();
    match error {
        Error::Invalid { path, reason } => {
            assert_eq!(path, "root.data");
            assert_eq!(reason, "EAN-13 check digit must be 7, got 6");
        }
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn code128_too_wide_behaves_like_escpos() {
    let document = document(&format!(
        r#"{{"schema":1,"root":{{"type":"barcode","kind":"code128","data":"{}"}}}}"#,
        "A".repeat(60)
    ));
    let message = |error: Error| match error {
        Error::Unsupported {
            reason: message, ..
        } => message,
        other => panic!("expected an unsupported error, got {other:?}"),
    };
    let star = message(
        encode(
            &document,
            &tsp100iv(),
            &Options::default().mode(RenderMode::Auto),
        )
        .unwrap_err(),
    );
    let escpos = message(
        encode(
            &document,
            &escpos_80mm(),
            &Options::default().mode(RenderMode::Auto),
        )
        .unwrap_err(),
    );
    assert_eq!(star, escpos);
}

#[test]
fn encoding_the_same_star_document_twice_is_equal() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hi"},
            {"type":"qr","data":"https://example.com/r/1"},
            {"type":"barcode","kind":"code128","data":"ABC-123"},
            {"type":"cut","mode":"partial"}
        ]}}"#,
    );
    let profile = tsp100iv();
    let first = encode(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    let second = encode(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert_eq!(first, second);
}

#[test]
fn the_star_encoder_still_rejects_a_wide_bitmap() {
    let bitmap = Bitmap::new(1032, 1).expect("bitmap");
    match protocol::encode(&[Op::Raster(bitmap)], &tsp100iv()) {
        Err(Error::Unsupported { path, reason }) => {
            assert_eq!(path, None);
            assert_eq!(reason, "raster width of 129 bytes (1 to 128)");
        }
        other => panic!("expected unsupported, got {other:?}"),
    }
}
