//! Cross-printer and determinism checks for raster output.
//!
//! These build only with the `raster`, `builtin-profiles` and `bundled-font`
//! features.

#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

use common::{fallback_painter, rasters};
use slipkit::{Document, Encoder, Painter, Profile, RenderMode, profile};
use slipkit_core::protocol::escpos;

/// A 100x50 PNG.
const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAANUlEQVR42u3WsQ0AMAgEsd9/abIANSLIt4DbSw0UCASyDkkTBAKBQCCQ/xFLBIFAIBDIIeQBbG/nCBAJGWAAAAAASUVORK5CYII=";

/// An image whose data is neither PNG nor JPEG.
const INVALID_IMAGE: &str = r#"{"schema":1,"root":{"type":"image","data":"AA=="}}"#;

/// A shaped line 37 dots wide in a 32-dot box, so drawing fails.
const OVERFLOWING_ARABIC: &str =
    r#"{"schema":1,"root":{"type":"text","content":"مرحبا","style":{"width":32}}}"#;

fn tm_t20iii() -> Profile {
    profile::by_id("TM-T20III").unwrap()
}

fn tm_p80() -> Profile {
    profile::by_id("TM-P80").unwrap()
}

fn tsp600() -> Profile {
    profile::by_id("TSP600").unwrap()
}

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

/// A column with a centered title, a divider, a space-between row, an image,
/// a QR code, a barcode, two feeds and a partial cut.
fn fixture() -> String {
    format!(
        r#"{{"schema":1,"root":{{"type":"column","style":{{"gap":8}},"children":[
            {{"type":"text","content":"KOPI SENJA","style":{{"size":[2,2],"bold":true,"align":"center"}}}},
            {{"type":"divider","char":"="}},
            {{"type":"row","style":{{"justify":"space-between"}},"children":[
                {{"type":"text","content":"Latte x2","style":{{"width":"70%"}}}},
                {{"type":"text","content":"56.000","style":{{"width":"12ch","align":"right"}}}}
            ]}},
            {{"type":"image","data":"{LOGO}"}},
            {{"type":"qr","data":"hi"}},
            {{"type":"barcode","kind":"code128","data":"ABC"}},
            {{"type":"feed","lines":2}},
            {{"type":"cut","mode":"partial"}}
        ]}}}}"#
    )
}

/// A column with Arabic, CJK, an image, a QR code and a barcode.
fn multilingual() -> String {
    format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"text","content":"مرحبا"}},
            {{"type":"text","content":"漢字"}},
            {{"type":"image","data":"{LOGO}"}},
            {{"type":"qr","data":"hi"}},
            {{"type":"barcode","kind":"code128","data":"ABC"}}
        ]}}}}"#
    )
}

/// Encodes with a comparable error, so two results can be checked for equality.
fn encoded(
    document: &Document,
    profile: &Profile,
    mode: RenderMode,
    painter: &Painter,
) -> Result<Vec<u8>, String> {
    Encoder::new(profile)
        .painter(painter)
        .mode(mode)
        .encode(document)
        .map(|output| output.bytes)
        .map_err(|error| error.to_string())
}

/// Asserts that two profiles print the same raster bytes, decode to the same
/// operations and hold the same raster payloads.
fn assert_same_raster(document: &Document, painter: &Painter, left: &Profile, right: &Profile) {
    let left_bytes = Encoder::new(left)
        .painter(painter)
        .mode(RenderMode::Raster)
        .encode(document)
        .expect("the raster document prints")
        .bytes;
    let right_bytes = Encoder::new(right)
        .painter(painter)
        .mode(RenderMode::Raster)
        .encode(document)
        .expect("the raster document prints")
        .bytes;
    assert_eq!(
        left_bytes, right_bytes,
        "{} and {} print different bytes",
        left.id, right.id
    );

    let left_ops = escpos::decode(&left_bytes, left);
    let right_ops = escpos::decode(&right_bytes, right);
    assert_eq!(
        left_ops, right_ops,
        "{} and {} decode to different op lists",
        left.id, right.id
    );

    let left_rasters = rasters(&left_ops);
    let right_rasters = rasters(&right_ops);
    assert_eq!(
        left_rasters.len(),
        right_rasters.len(),
        "{} and {} print different raster counts",
        left.id,
        right.id
    );
    assert!(!left_rasters.is_empty(), "the fixture prints raster images");
    for (index, (left, right)) in left_rasters.iter().zip(&right_rasters).enumerate() {
        assert_eq!(left.width(), right.width(), "raster {index} width differs");
        assert_eq!(
            left.height(),
            right.height(),
            "raster {index} height differs"
        );
        assert_eq!(left.data(), right.data(), "raster {index} rows differ");
    }
}

#[test]
fn raster_mode_prints_the_same_bytes_on_two_brands() {
    let painter = Painter::new().expect("the bundled font loads");
    let document = document(&fixture());
    assert_same_raster(&document, &painter, &tm_t20iii(), &tsp600());
}

#[test]
fn raster_mode_prints_the_same_bytes_on_the_epson_pair() {
    let painter = Painter::new().expect("the bundled font loads");
    let document = document(&fixture());
    assert_same_raster(&document, &painter, &tm_t20iii(), &tm_p80());
}

#[test]
fn auto_mode_prints_different_bytes_on_the_brands() {
    let painter = Painter::new().expect("the bundled font loads");
    let document = document(&fixture());

    assert_ne!(
        encoded(&document, &tm_t20iii(), RenderMode::Auto, &painter),
        encoded(&document, &tsp600(), RenderMode::Auto, &painter),
        "the native grid follows the main brands"
    );
    assert_ne!(
        encoded(&document, &tm_t20iii(), RenderMode::Auto, &painter),
        encoded(&document, &tm_p80(), RenderMode::Auto, &painter),
        "the native grid follows the Epson brands"
    );
}

#[test]
fn two_painters_built_the_same_way_print_the_same_bytes() {
    let document = document(&multilingual());
    let profile = tm_t20iii();

    for mode in [RenderMode::Raster, RenderMode::Auto] {
        let left = fallback_painter();
        let right = fallback_painter();
        let left = encoded(&document, &profile, mode, &left);
        let right = encoded(&document, &profile, mode, &right);
        assert!(
            left.is_ok() && right.is_ok(),
            "{mode:?} must print the multilingual document"
        );
        assert_eq!(
            left, right,
            "{mode:?} output differs between equal painters"
        );
    }
}

/// Every document kind, including two that fail to draw.
fn documents() -> Vec<String> {
    vec![
        // Nested column and row.
        r#"{"schema":1,"root":{"type":"column","style":{"gap":8},"children":[
            {"type":"row","style":{"justify":"space-between"},"children":[
                {"type":"text","content":"Latte"},
                {"type":"text","content":"56.000","style":{"align":"right"}}
            ]},
            {"type":"column","children":[
                {"type":"text","content":"nested","style":{"align":"center"}}
            ]}
        ]}}"#
            .to_string(),
        // Latin text with bold, underline, invert and magnification.
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Bold","style":{"bold":true}},
            {"type":"text","content":"Underline","style":{"underline":true}},
            {"type":"text","content":"Invert","style":{"invert":true}},
            {"type":"text","content":"Big","style":{"size":[2,3]}}
        ]}}"#
            .to_string(),
        r#"{"schema":1,"root":{"type":"text","content":"漢字"}}"#.to_string(),
        r#"{"schema":1,"root":{"type":"text","content":"مرحبا"}}"#.to_string(),
        // Explicit dot, character and percentage widths.
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"chars","style":{"width":"12ch"}},
            {"type":"text","content":"half","style":{"width":"50%","align":"right"}},
            {"type":"text","content":"dots","style":{"width":384}}
        ]}}"#
            .to_string(),
        format!(r#"{{"schema":1,"root":{{"type":"image","data":"{LOGO}"}}}}"#),
        r#"{"schema":1,"root":{"type":"qr","data":"hi"}}"#.to_string(),
        r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC"}}"#.to_string(),
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Done"},
            {"type":"feed","lines":2},
            {"type":"cut","mode":"partial"}
        ]}}"#
            .to_string(),
        fixture(),
        INVALID_IMAGE.to_string(),
        OVERFLOWING_ARABIC.to_string(),
    ]
}

#[test]
fn raster_code39_and_itf_match_between_the_brands() {
    let painter = Painter::new().expect("the bundled font loads");
    for json in [
        r#"{"schema":1,"root":{"type":"barcode","kind":"code39","data":"AB"}}"#,
        r#"{"schema":1,"root":{"type":"barcode","kind":"itf","data":"1234"}}"#,
    ] {
        let document = document(json);
        assert_same_raster(&document, &painter, &tm_t20iii(), &tsp600());
    }
}

#[test]
fn raster_mode_matches_on_the_document_table() {
    let painter = fallback_painter();
    let pairs = [(tm_t20iii(), tsp600()), (tm_t20iii(), tm_p80())];
    let mut failures = 0;

    for json in documents() {
        let document = document(&json);
        let mut failed = false;
        for (left, right) in &pairs {
            let left = encoded(&document, left, RenderMode::Raster, &painter);
            let right = encoded(&document, right, RenderMode::Raster, &painter);
            assert_eq!(left, right, "the results differ on {json}");
            failed |= left.is_err();
        }
        failures += usize::from(failed);
    }

    assert_eq!(failures, 2, "the table holds two failing documents");
}

#[test]
fn the_failing_documents_name_their_reasons() {
    let painter = fallback_painter();
    let cases = [
        (INVALID_IMAGE, "image data is not a PNG or JPEG"),
        (OVERFLOWING_ARABIC, "shaped text is"),
    ];

    for (json, expected) in cases {
        let document = document(json);
        let t20 = tm_t20iii();
        let tsp = tsp600();
        match encoded(&document, &t20, RenderMode::Raster, &painter) {
            Err(reason) => {
                assert!(
                    reason.contains(expected),
                    "the reason on {} names the failure: {reason}",
                    t20.id
                );
                let other = encoded(&document, &tsp, RenderMode::Raster, &painter);
                assert_eq!(
                    other.as_ref().err(),
                    Some(&reason),
                    "{} and {} name the same reason",
                    t20.id,
                    tsp.id
                );
            }
            Ok(_) => panic!("{json} must fail to draw"),
        }
    }
}

#[test]
fn auto_right_aligned_text_differs_between_the_brands() {
    let painter = Painter::new().expect("the bundled font loads");
    let document = document(
        r#"{"schema":1,"root":{"type":"text","content":"Total","style":{"align":"right"}}}"#,
    );

    assert_ne!(
        encoded(&document, &tm_t20iii(), RenderMode::Auto, &painter),
        encoded(&document, &tsp600(), RenderMode::Auto, &painter),
        "native alignment follows the main profile grid"
    );
    assert_ne!(
        encoded(&document, &tm_t20iii(), RenderMode::Auto, &painter),
        encoded(&document, &tm_p80(), RenderMode::Auto, &painter),
        "native alignment follows the Epson profile grid"
    );
}

fn tsp100iv() -> Profile {
    profile::by_id("TSP100IV").unwrap()
}

fn sm_l300() -> Profile {
    profile::by_id("SM-L300").unwrap()
}

/// Returns the payload of every Star raster image in `bytes`.
///
/// It reads both raster forms: `ESC GS S` with the packed rows after a
/// nine-byte header, and `ESC GS X` with a compressed stream after a 13-byte
/// header. The compressed stream is decompressed before it is returned.
///
/// The parser jumps from header to header with the length fields, so it never
/// looks for a header inside a payload.
fn star_rasters(bytes: &[u8]) -> Vec<Vec<u8>> {
    common::star_rasters(bytes)
}

#[test]
fn star_rasters_reads_both_forms() {
    let mut stream = Vec::new();
    stream.extend([0x1B, 0x1D, 0x53, 1, 1, 0, 8, 0, 0]);
    stream.extend([0xAA; 8]);
    stream.extend([0x1B, 0x1D, 0x58, 1, 1, 0, 8, 0, 2, 0, 0, 0, 0, 0xF9, 0x00]);
    let payloads = star_rasters(&stream);
    assert_eq!(payloads.len(), 2);
    assert_eq!(payloads[0], vec![0xAA; 8]);
    assert_eq!(payloads[1], vec![0x00; 8]);
}

#[test]
#[should_panic(expected = "truncated")]
fn star_rasters_rejects_a_truncated_block() {
    let stream = [0x1B, 0x1D, 0x58, 1, 1, 0, 8, 0, 1, 0, 0, 0, 0, 0xF1];
    let _ = star_rasters(&stream);
}

#[test]
fn star_rasters_reads_a_literal_run_that_fills_the_image() {
    let mut stream = Vec::new();
    stream.extend([0x1B, 0x1D, 0x58, 1, 1, 0, 1, 0, 2, 0, 0, 0, 0, 0x00, 0xAB]);
    assert_eq!(star_rasters(&stream), vec![vec![0xAB]]);
}

#[test]
fn star_rasters_skips_a_noop_header() {
    let mut stream = Vec::new();
    stream.extend([
        0x1B, 0x1D, 0x58, 1, 1, 0, 8, 0, 3, 0, 0, 0, 0, 0x80, 0xF9, 0x00,
    ]);
    assert_eq!(star_rasters(&stream), vec![vec![0x00; 8]]);
}

#[test]
#[should_panic(expected = "truncated")]
fn star_rasters_rejects_a_truncated_header() {
    let stream = [0x1B, 0x1D, 0x53];
    let _ = star_rasters(&stream);
}

#[test]
#[should_panic(expected = "length")]
fn star_rasters_rejects_a_length_mismatch() {
    let stream = [0x1B, 0x1D, 0x58, 1, 1, 0, 8, 0, 2, 0, 0, 0, 0, 0xF1, 0x00];
    let _ = star_rasters(&stream);
}

#[test]
#[should_panic(expected = "decompressor consumed")]
fn star_rasters_rejects_a_declared_length_past_the_stream() {
    let mut stream = Vec::new();
    stream.extend([0x1B, 0x1D, 0x58, 1, 1, 0, 1, 0, 4, 0, 0, 0, 0]);
    stream.extend([0x00, 0xAB, 0x00, 0xCD]);
    let _ = star_rasters(&stream);
}

/// Asserts that the Star and ESC/POS raster payloads match for every document.
///
/// Both brands rasterize to the same bitmap, so the payloads agree byte for
/// byte. A document that fails to draw fails on both with the same reason.
///
/// The comparison runs on TSP100IV, which emits raw raster blocks, and on
/// SM-L300, whose blocks compress when the compressed form is smaller, so the
/// decompressed stream is compared too.
///
/// The feed difference is framing, not payload: Star `FeedLines` is `n * 32`
/// dots and the Star cut feed is firmware-defined, against about `n * 34` on
/// ESC/POS at 203 dpi. The comparison covers the raster payload bytes only.
#[test]
fn raster_payloads_match_between_star_and_escpos() {
    let painter = fallback_painter();
    let epson = profile::by_id("generic-80mm").unwrap();
    let stars = [tsp100iv(), sm_l300()];
    let mut failures = 0;

    for star in &stars {
        for json in documents() {
            let document = document(&json);
            let epson_outcome = encoded(&document, &epson, RenderMode::Raster, &painter);
            let star_outcome = encoded(&document, star, RenderMode::Raster, &painter);
            match (epson_outcome, star_outcome) {
                (Ok(epson_bytes), Ok(star_bytes)) => {
                    let epson_ops = escpos::decode(&epson_bytes, &epson);
                    let epson_payloads: Vec<&[u8]> = rasters(&epson_ops)
                        .iter()
                        .map(|bitmap| bitmap.data())
                        .collect();
                    let star_payloads = star_rasters(&star_bytes);
                    assert_eq!(
                        epson_payloads.len(),
                        star_payloads.len(),
                        "the raster counts differ on {json} on {}",
                        star.id
                    );
                    assert!(
                        !star_payloads.is_empty(),
                        "the document prints raster images: {json} on {}",
                        star.id
                    );
                    for (index, (epson_payload, star_payload)) in
                        epson_payloads.iter().zip(&star_payloads).enumerate()
                    {
                        assert_eq!(
                            *epson_payload,
                            star_payload.as_slice(),
                            "raster {index} payloads differ on {json} on {}",
                            star.id
                        );
                    }
                }
                (Err(epson_reason), Err(star_reason)) => {
                    failures += 1;
                    assert_eq!(
                        epson_reason, star_reason,
                        "the reasons differ on {json} on {}",
                        star.id
                    );
                }
                (epson_outcome, star_outcome) => {
                    let describe = |outcome: &Result<Vec<u8>, String>| match outcome {
                        Ok(_) => String::from("ok"),
                        Err(reason) => reason.clone(),
                    };
                    panic!(
                        "{} and {} disagree on {json}: epson {}, star {}",
                        epson.id,
                        star.id,
                        describe(&epson_outcome),
                        describe(&star_outcome)
                    )
                }
            }
        }
    }

    assert_eq!(
        failures,
        2 * stars.len(),
        "the table holds two failing documents per profile"
    );
}
