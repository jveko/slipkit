//! Paper accounting for printed documents.
#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

use common::advance::{CUT_FEED_DOTS, STAR_LINE_DOTS, esc_pos_line_dots};
use common::cases;
use common::docgen::{CHECKER_PNG_BASE64, DocNode};
use common::star_walker::walk;
use proptest::prelude::*;
use slipkit::{Document, Node};
use slipkit_core::model::{BarcodeKind, Container, Ecc, Font, Hri, Style, Text, TextAlign};
use slipkit_core::profile::{Profile, Protocol};
use slipkit_core::protocol::Op;

fn native_pitch(profile: &Profile) -> u32 {
    match profile.protocol {
        Protocol::StarPrnt => STAR_LINE_DOTS,
        Protocol::EscPos => esc_pos_line_dots(profile.dpi()),
        _ => unreachable!("the paper profiles use a known protocol"),
    }
}

fn content_bottom(profile: &Profile, document: &Document) -> u32 {
    let laid = slipkit_core::layout::layout(document, profile);
    laid.leaves
        .iter()
        .filter(|leaf| {
            matches!(
                leaf.node,
                Node::Text(_) | Node::Divider(_) | Node::Image(_) | Node::Qr(_) | Node::Barcode(_)
            )
        })
        .map(|leaf| leaf.y + leaf.height)
        .max()
        .unwrap_or(0)
}

fn feed_dots(profile: &Profile, document: &Document) -> u32 {
    let laid = slipkit_core::layout::layout(document, profile);
    laid.leaves
        .iter()
        .filter_map(|leaf| match leaf.node {
            Node::Feed(feed) => Some(u32::from(feed.lines)),
            _ => None,
        })
        .sum::<u32>()
        * native_pitch(profile)
}

#[test]
fn paper_advance_matches_the_content() {
    assert!(
        CUT_FEED_DOTS.is_none(),
        "the firmware cut feed is not counted"
    );
    let painter = slipkit::Painter::new().unwrap();
    let ids = [
        "generic-80mm",
        "generic-58mm",
        "TM-T88V",
        "TSP100IV",
        "SM-L200",
        "SM-L300",
        "mPOP",
    ];
    let seed = 0x9a9e_1234_5678_abcd_u64;
    for (index, id) in ids.iter().enumerate() {
        let profile = slipkit::profile::by_id(id).unwrap();
        let config = proptest::test_runner::Config {
            cases: cases(16),
            rng_seed: proptest::test_runner::RngSeed::Fixed(seed ^ index as u64),
            failure_persistence: None,
            ..proptest::test_runner::Config::default()
        };
        let mut runner = proptest::test_runner::TestRunner::new(config);
        let strategy = paper_document(&profile);
        runner
            .run(&strategy, |document| {
                let laid = slipkit_core::layout::layout(&document, &profile);
                let expected = content_bottom(&profile, &document) + feed_dots(&profile, &document);
                assert!(content_bottom(&profile, &document) <= laid.height);
                for mode in [slipkit::RenderMode::Auto, slipkit::RenderMode::Raster] {
                    let options = slipkit::Options::default().mode(mode);
                    let ops = slipkit_core::to_ops_with(
                        &document,
                        &profile,
                        &options,
                        &slipkit_render::Rasterizer::new(&painter),
                    )
                    .map_err(|e| {
                        proptest::test_runner::TestCaseError::fail(format!("lower: {e}"))
                    })?;
                    let bytes = slipkit_core::protocol::encode(&ops, &profile).map_err(|e| {
                        proptest::test_runner::TestCaseError::fail(format!("encode: {e}"))
                    })?;
                    match profile.protocol {
                        Protocol::StarPrnt => {
                            let walked = walk(&bytes, &profile)
                                .map_err(proptest::test_runner::TestCaseError::fail)?;
                            if mode == slipkit::RenderMode::Auto {
                                assert_eq!(walked.paper_dots, expected, "{id} {mode:?}");
                            } else if feed_dots(&profile, &document) == 0 {
                                let rendered = slipkit_render::render_with(
                                    &painter, &ops, &profile,
                                )
                                .map_err(|e| {
                                    proptest::test_runner::TestCaseError::fail(format!(
                                        "render: {e}"
                                    ))
                                })?;
                                assert_eq!(
                                    walked.paper_dots,
                                    u32::from(rendered.height()),
                                    "{id} {mode:?}"
                                );
                            }
                        }
                        Protocol::EscPos if mode == slipkit::RenderMode::Auto => {
                            let decoded = slipkit_core::protocol::escpos::decode(&bytes, &profile);
                            let rendered = slipkit_render::render_with(
                                &painter, &decoded, &profile,
                            )
                            .map_err(|e| {
                                proptest::test_runner::TestCaseError::fail(format!("render: {e}"))
                            })?;
                            assert_eq!(u32::from(rendered.height()), expected, "{id} {mode:?}");
                        }
                        Protocol::EscPos => {}
                        _ => {}
                    }
                }
                Ok(())
            })
            .expect("the paper property runs");
    }
}

#[test]
fn paper_matches_the_measured_columns() {
    let painter = slipkit::Painter::new().unwrap();
    let document = Document::from_json(&format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
        {{"type":"text","content":"Hi"}},
        {{"type":"qr","data":"AB","ecc":"m"}},
        {{"type":"barcode","kind":"ean13","data":"400638133393","hri":"below"}},
        {{"type":"image","data":"{CHECKER_PNG_BASE64}"}},
        {{"type":"feed","lines":2}},
        {{"type":"text","content":"Bye"}}
    ]}}}}"#
    ))
    .unwrap();
    let cases = [("TSP100IV", 414), ("generic-80mm", 422), ("TM-T88V", 406)];
    for (id, expected) in cases {
        let profile = slipkit::profile::by_id(id).unwrap();
        let options = slipkit::Options::default().mode(slipkit::RenderMode::Auto);
        let ops = slipkit_core::to_ops_with(
            &document,
            &profile,
            &options,
            &slipkit_render::Rasterizer::new(&painter),
        )
        .unwrap();
        let bytes = slipkit_core::protocol::encode(&ops, &profile).unwrap();
        match profile.protocol {
            Protocol::StarPrnt => {
                assert_eq!(walk(&bytes, &profile).unwrap().paper_dots, expected, "{id}")
            }
            Protocol::EscPos => {
                let decoded = slipkit_core::protocol::escpos::decode(&bytes, &profile);
                let rendered = slipkit_render::render_with(&painter, &decoded, &profile).unwrap();
                assert_eq!(u32::from(rendered.height()), expected, "{id}");
            }
            _ => {}
        }
    }
    let qr_only =
        Document::from_json(r#"{"schema":1,"root":{"type":"qr","data":"AB","ecc":"m"}}"#).unwrap();
    let profile = slipkit::profile::by_id("generic-80mm").unwrap();
    let laid = slipkit_core::layout::layout(&qr_only, &profile);
    let options = slipkit::Options::default().mode(slipkit::RenderMode::Auto);
    let ops = slipkit_core::to_ops_with(
        &qr_only,
        &profile,
        &options,
        &slipkit_render::Rasterizer::new(&painter),
    )
    .unwrap();
    let bytes = slipkit_core::protocol::encode(&ops, &profile).unwrap();
    let decoded = slipkit_core::protocol::escpos::decode(&bytes, &profile);
    let rendered = slipkit_render::render_with(&painter, &decoded, &profile).unwrap();
    assert_eq!(laid.height, 174);
    assert_eq!(content_bottom(&profile, &qr_only), 150);
    assert_eq!(u32::from(rendered.height()), 150);
}

#[test]
fn printed_lines_match_the_layout() {
    let mut ok = 0;
    for profile in slipkit_core::profile::builtin().unwrap() {
        let mut profile_ok = 0;
        for (leaves, lines) in [(1usize, 1usize), (2, 3), (4, 4), (3, 2)] {
            let children: Vec<Node> = (0..leaves)
                .map(|leaf| {
                    let content = (0..lines)
                        .map(|line| format!("leaf {leaf} line {line}"))
                        .collect::<Vec<_>>()
                        .join("\n");
                    Node::Text(Text {
                        content,
                        style: Style::default(),
                    })
                })
                .collect();
            let document = Document::new(Node::Column(Container {
                style: Style::default(),
                children,
            }));
            let laid = slipkit_core::layout::layout(&document, &profile);
            let expected: usize = laid
                .leaves
                .iter()
                .filter(|leaf| matches!(leaf.node, Node::Text(_)))
                .map(|leaf| leaf.lines.len())
                .sum();
            let options = slipkit::Options::default().mode(slipkit::RenderMode::Auto);
            match slipkit_core::to_ops(&document, &profile, &options) {
                Ok(ops) => {
                    let actual = ops.iter().filter(|op| matches!(op, Op::LineFeed)).count();
                    assert_eq!(
                        actual, expected,
                        "{} leaves {leaves} lines {lines}",
                        profile.id
                    );
                    assert!(
                        !ops.iter().any(|op| matches!(op, Op::Raster(_))),
                        "{}",
                        profile.id
                    );
                    profile_ok += 1;
                }
                Err(slipkit::Error::Unsupported { reason, .. }) => {
                    assert_eq!(profile.id, "AF-240", "{reason}");
                }
                Err(error) => panic!("{}: {error}", profile.id),
            }
        }
        if profile_ok == 4 {
            ok += 1;
        }
    }
    assert!(ok >= 60, "text lowered on {ok} of 61 profiles");
}

#[test]
fn a_tall_document_keeps_every_line() {
    let painter = slipkit::Painter::new().unwrap();
    let content = (0..2_100)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let document = Document::new(Node::Text(Text {
        content,
        style: Style::default(),
    }));
    for id in ["generic-80mm", "TSP100IV"] {
        let profile = slipkit::profile::by_id(id).unwrap();
        let auto = slipkit::Encoder::new(&profile)
            .painter(&painter)
            .mode(slipkit::RenderMode::Auto)
            .encode(&document)
            .expect("auto output is below MAX_DOTS")
            .bytes;
        let options = slipkit::Options::default().mode(slipkit::RenderMode::Auto);
        let ops = slipkit_core::to_ops_with(
            &document,
            &profile,
            &options,
            &slipkit_render::Rasterizer::new(&painter),
        )
        .unwrap();
        assert_eq!(
            ops.iter().filter(|op| matches!(op, Op::LineFeed)).count(),
            2_100,
            "{id}"
        );
        let expected = content_bottom(&profile, &document) + feed_dots(&profile, &document);
        match profile.protocol {
            Protocol::StarPrnt => {
                assert_eq!(walk(&auto, &profile).unwrap().paper_dots, expected, "{id}")
            }
            Protocol::EscPos => {
                let decoded = slipkit_core::protocol::escpos::decode(&auto, &profile);
                assert_eq!(
                    decoded
                        .iter()
                        .filter(|op| matches!(op, Op::LineFeed))
                        .count(),
                    2_100,
                    "{id}"
                );
                assert!(
                    matches!(
                        slipkit_render::render_with(&painter, &decoded, &profile),
                        Err(slipkit_render::Error::PageTooLarge)
                    ),
                    "the preview cannot hold a 71,400-dot page"
                );
            }
            _ => {}
        }
        match slipkit::Encoder::new(&profile)
            .painter(&painter)
            .mode(slipkit::RenderMode::Raster)
            .encode(&document)
        {
            Err(slipkit::Error::Render { path, reason }) => {
                assert_eq!(path.as_deref(), Some("root"));
                assert_eq!(reason, "the page is too tall to draw");
            }
            Err(error) => panic!("{id}: {error}"),
            Ok(_) => panic!("{id}: raster must reject the 71,400-dot page, not truncate it"),
        }
    }
}

fn printable(max: usize) -> impl Strategy<Value = String> {
    proptest::string::string_regex(&format!("[ -~]{{1,{max}}}")).unwrap()
}

fn digits(n: usize) -> impl Strategy<Value = String> {
    proptest::collection::vec(0u8..10, n)
        .prop_map(|d| d.into_iter().map(|x| char::from(b'0' + x)).collect())
}

fn check(body: &str) -> String {
    let sum: u32 = body
        .bytes()
        .rev()
        .enumerate()
        .map(|(i, d)| u32::from(d - b'0') * if i % 2 == 0 { 3 } else { 1 })
        .sum();
    format!("{body}{}", (10 - sum % 10) % 10)
}

fn pstyle() -> impl Strategy<Value = Style> {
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
    )
        .prop_map(|(h, bold, underline, invert, font, align)| Style {
            size: h.map(|h| [1, h]),
            bold,
            underline,
            invert,
            font,
            align,
            ..Style::default()
        })
}

fn paper_document(_profile: &Profile) -> impl Strategy<Value = Document> {
    let barcode = prop_oneof![
        digits(12).prop_map(|d| (BarcodeKind::Ean13, check(&d))),
        digits(7).prop_map(|d| (BarcodeKind::Ean8, check(&d))),
        (1usize..=3)
            .prop_flat_map(|n| digits(2 * n))
            .prop_map(|d| (BarcodeKind::Itf, d)),
        proptest::string::string_regex("[0-9A-Z $%+./-]{1,6}")
            .unwrap()
            .prop_map(|d| (BarcodeKind::Code39, d)),
        proptest::string::string_regex("[!-~]{1,6}")
            .unwrap()
            .prop_map(|d| (BarcodeKind::Code128, d)),
    ];
    let leaf = prop_oneof![
        (printable(18), pstyle()).prop_map(|(content, style)| DocNode::Text { content, style }),
        (
            printable(18),
            1u8..=4,
            prop_oneof![Just(Ecc::L), Just(Ecc::M), Just(Ecc::Q), Just(Ecc::H)],
            pstyle()
        )
            .prop_map(|(data, module, ecc, style)| DocNode::Qr {
                data,
                module,
                ecc,
                style
            }),
        (
            barcode,
            1u8..=120,
            prop_oneof![Just(Hri::None), Just(Hri::Below)],
            pstyle()
        )
            .prop_map(|((kind, data), height, hri, style)| DocNode::Barcode {
                kind,
                data,
                height,
                hri,
                style
            }),
        pstyle().prop_map(DocNode::Image),
        (prop_oneof![Just('-'), Just('=')], pstyle())
            .prop_map(|(fill, style)| DocNode::Divider { fill, style }),
        Just(DocNode::Spacer(Style::default())),
        (1u8..=2).prop_map(DocNode::Feed),
    ];
    proptest::collection::vec(leaf, 0..=4).prop_map(|further| {
        let mut children = vec![DocNode::Text {
            content: String::from("lead"),
            style: Style::default(),
        }];
        children.extend(further);
        Document::new(
            DocNode::Column {
                style: Style::default(),
                children,
            }
            .node(),
        )
    })
}
