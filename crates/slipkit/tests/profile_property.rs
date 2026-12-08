//! Every-profile document property.
#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

use std::collections::BTreeSet;

use common::cases;
use common::docgen::DocNode;
use common::star_normalize;
use common::star_walker::walk;
use proptest::prelude::*;
use slipkit::{Document, Node};
use slipkit_core::model::{BarcodeKind, CutMode, Ecc, Feed, Font, Hri, Length, Style, TextAlign};
use slipkit_core::profile::{Profile, Protocol};
use slipkit_core::protocol::Op;

#[test]
fn every_profile_document_property() {
    let painter = slipkit::Painter::new().unwrap();
    let profiles = slipkit_core::profile::builtin().unwrap();
    assert_eq!(profiles.len(), 61);
    let total_ok = std::cell::Cell::new(0_u32);
    let total = std::cell::Cell::new(0_u32);
    let star_ok = std::cell::Cell::new(0_u32);
    let star_total = std::cell::Cell::new(0_u32);
    let kinds = std::cell::RefCell::new(BTreeSet::new());
    for (index, profile) in profiles.iter().enumerate() {
        let config = proptest::test_runner::Config {
            cases: cases(16),
            rng_seed: proptest::test_runner::RngSeed::Fixed(
                0xabc0_1234_5678_9def_u64 ^ index as u64,
            ),
            failure_persistence: None,
            ..proptest::test_runner::Config::default()
        };
        let mut runner = proptest::test_runner::TestRunner::new(config);
        let strategy = document_strategy();
        let auto_ok = std::cell::Cell::new(0_u32);
        let raster_ok = std::cell::Cell::new(0_u32);
        let native_ok = std::cell::Cell::new(0_u32);
        // Runs the lowering, encode, determinism, native width, walk and
        // round-trip checks on one document in one mode. `Ok(false)` means the
        // lowering reported the document unsupported.
        let attempt = |document: &Document, mode: slipkit::RenderMode| -> Result<bool, String> {
            let laid = slipkit_core::layout::layout(document, profile);
            let options = slipkit_core::Options::default().mode(mode);
            let result = slipkit_core::to_ops_with(
                document,
                profile,
                &options,
                &slipkit_render::Rasterizer::new(&painter),
            );
            let Ok(ops) = result else {
                return Ok(false);
            };
            let bytes = slipkit_core::protocol::encode(&ops, profile)
                .map_err(|e| format!("encode: {e}"))?;
            let again = slipkit_core::protocol::encode(&ops, profile)
                .map_err(|e| format!("encode: {e}"))?;
            assert_eq!(bytes, again, "{} {mode:?}", profile.id);
            check_native_width(&ops, profile, laid.width)?;
            if profile.protocol == Protocol::StarPrnt {
                walk(&bytes, profile)?;
            }
            if profile.protocol == Protocol::EscPos {
                let decoded = slipkit_core::protocol::escpos::decode(&bytes, profile);
                assert!(
                    !decoded.iter().any(|op| matches!(op, Op::Unknown(_))),
                    "{} {mode:?}",
                    profile.id
                );
                let merged = merge_text(&ops);
                assert_eq!(decoded, merged, "{} {mode:?}", profile.id);
            }
            if profile.protocol == Protocol::StarPrnt {
                let decoded = slipkit_core::protocol::starprnt::decode(&bytes, profile);
                assert!(
                    !decoded.iter().any(|op| matches!(op, Op::Unknown(_))),
                    "{} {mode:?} decodes with an unknown command",
                    profile.id
                );
                assert_eq!(
                    star_normalize::normalize(profile, &decoded),
                    star_normalize::normalize(profile, &ops),
                    "{} {mode:?}",
                    profile.id
                );
            }
            Ok(true)
        };
        let fixed = Document::new(Node::Feed(Feed { lines: 1 }));
        for mode in [slipkit::RenderMode::Auto, slipkit::RenderMode::Raster] {
            assert!(
                attempt(&fixed, mode)
                    .unwrap_or_else(|error| panic!("{} {mode:?} feed-only: {error}", profile.id)),
                "{} {mode:?} feed-only lowers",
                profile.id
            );
            collect_kinds(&fixed.root, &mut |node| {
                kinds.borrow_mut().insert(node_kind(node));
            });
        }
        runner
            .run(&strategy, |document| {
                let modes: &[slipkit::RenderMode] = match profile.protocol {
                    Protocol::StarPrnt => &[
                        slipkit::RenderMode::Auto,
                        slipkit::RenderMode::Raster,
                        slipkit::RenderMode::Native,
                    ],
                    _ => &[slipkit::RenderMode::Auto, slipkit::RenderMode::Raster],
                };
                for &mode in modes {
                    let native = profile.protocol == Protocol::StarPrnt
                        && mode == slipkit::RenderMode::Native;
                    if !native {
                        total.set(total.get() + 1);
                        if profile.protocol == Protocol::StarPrnt {
                            star_total.set(star_total.get() + 1);
                        }
                    }
                    if !attempt(&document, mode)
                        .map_err(proptest::test_runner::TestCaseError::fail)?
                    {
                        continue;
                    }
                    if native {
                        native_ok.set(native_ok.get() + 1);
                        continue;
                    }
                    total_ok.set(total_ok.get() + 1);
                    if profile.protocol == Protocol::StarPrnt {
                        star_ok.set(star_ok.get() + 1);
                    }
                    match mode {
                        slipkit::RenderMode::Auto => auto_ok.set(auto_ok.get() + 1),
                        _ => raster_ok.set(raster_ok.get() + 1),
                    }
                    collect_kinds(&document.root, &mut |node| {
                        kinds.borrow_mut().insert(node_kind(node));
                    });
                }
                Ok(())
            })
            .expect("the every-profile property runs");
        eprintln!(
            "PROFILE {} auto {} raster {} native {}",
            profile.id,
            auto_ok.get(),
            raster_ok.get(),
            native_ok.get()
        );
        // AF-240 cannot lower generated documents, so it has no generated
        // success to count. Its fixed feed-only document still runs above.
        if profile.id != "AF-240" {
            assert!(auto_ok.get() > 0, "{} auto success", profile.id);
            if profile.caps.bit_image_raster {
                assert!(raster_ok.get() > 0, "{} raster success", profile.id);
            }
        }
        if profile.protocol == Protocol::StarPrnt {
            assert!(native_ok.get() > 0, "{} native success", profile.id);
        }
    }
    eprintln!(
        "SHARE overall {}/{} star {}/{}",
        total_ok.get(),
        total.get(),
        star_ok.get(),
        star_total.get()
    );
    assert!(
        total_ok.get() * 10 >= total.get() * 7,
        "overall {}/{}",
        total_ok.get(),
        total.get()
    );
    assert!(
        star_ok.get() * 10 >= star_total.get() * 8,
        "star {}/{}",
        star_ok.get(),
        star_total.get()
    );
    for kind in [
        "text", "qr", "barcode", "image", "divider", "spacer", "feed", "cut", "drawer",
    ] {
        assert!(kinds.borrow().contains(kind), "the generator covers {kind}");
    }
}

/// Feeds that span more than one command, and a motion unit other than the dpi.
#[test]
fn a_fixed_op_list_round_trips() {
    let profile = slipkit::profile::by_id("TSP100IV").unwrap();
    let ops = [
        Op::Init,
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        Op::MotionUnits {
            horizontal: 203,
            vertical: 90,
        },
        Op::CodePage(1),
        Op::FeedDots(200),
        Op::LineFeed,
        Op::FeedLines(200),
        Op::LineSpacing(48),
        Op::FeedLines(200),
        Op::Text(String::from("AB")),
        Op::LineFeed,
        Op::LineSpacing(144),
        Op::Size {
            width: 6,
            height: 6,
        },
        Op::Text(String::from("C")),
        Op::LineFeed,
        Op::Size {
            width: 1,
            height: 1,
        },
        Op::LineSpacingDefault,
        Op::FeedLines(1),
    ];
    let bytes = slipkit_core::protocol::encode(&ops, &profile).unwrap();
    let decoded = slipkit_core::protocol::starprnt::decode(&bytes, &profile);
    assert!(
        !decoded.iter().any(|op| matches!(op, Op::Unknown(_))),
        "{decoded:?}"
    );
    assert_eq!(
        star_normalize::normalize(&profile, &decoded),
        star_normalize::normalize(&profile, &ops)
    );
}

/// State that resets at `Init`, and the zero and empty forms the encoder drops.
#[test]
fn folded_state_and_dropped_operations_round_trip() {
    let profile = slipkit::profile::by_id("TSP100IV").unwrap();
    let ops = [
        Op::CodePage(1),
        Op::MotionUnits {
            horizontal: 203,
            vertical: 90,
        },
        Op::LineSpacing(48),
        Op::FeedDots(0),
        Op::FeedLines(0),
        Op::Text(String::from("A")),
        Op::Text(String::from("B")),
        Op::Init,
        Op::CodePage(1),
        Op::Text(String::new()),
        Op::MotionUnits {
            horizontal: 203,
            vertical: 0,
        },
        Op::FeedDots(10),
        Op::FeedLines(1),
    ];
    let bytes = slipkit_core::protocol::encode(&ops, &profile).unwrap();
    let decoded = slipkit_core::protocol::starprnt::decode(&bytes, &profile);
    assert!(
        !decoded.iter().any(|op| matches!(op, Op::Unknown(_))),
        "{decoded:?}"
    );
    assert_eq!(
        star_normalize::normalize(&profile, &decoded),
        star_normalize::normalize(&profile, &ops)
    );
}

/// A zero vertical motion unit returns to the default instead of inheriting
/// the unit set before it, even when no `Init` precedes it.
#[test]
fn zero_motion_units_reset_the_vertical_unit() {
    let profile = slipkit::profile::by_id("TSP100IV").unwrap();
    let ops = [
        Op::MotionUnits {
            horizontal: 203,
            vertical: 90,
        },
        Op::FeedDots(10),
        Op::MotionUnits {
            horizontal: 203,
            vertical: 0,
        },
        Op::FeedDots(10),
    ];
    let bytes = slipkit_core::protocol::encode(&ops, &profile).unwrap();
    let decoded = slipkit_core::protocol::starprnt::decode(&bytes, &profile);
    assert!(
        !decoded.iter().any(|op| matches!(op, Op::Unknown(_))),
        "{decoded:?}"
    );
    assert_eq!(
        star_normalize::normalize(&profile, &decoded),
        star_normalize::normalize(&profile, &ops)
    );
}

fn check_native_width(ops: &[Op], profile: &Profile, grid: u16) -> Result<(), String> {
    let mut font = Font::A;
    let mut size = 1u32;
    let mut used = 0u32;
    for op in ops {
        match op {
            Op::Init => {
                font = Font::A;
                size = 1;
                used = 0;
            }
            Op::Font(found) => font = *found,
            Op::Size { width, .. } => size = u32::from(*width),
            Op::Text(text) => {
                used += text.chars().count() as u32 * u32::from(profile.cell(font).width) * size;
                if used > u32::from(grid) {
                    return Err(format!(
                        "{}: line of {used} dots on grid {grid}",
                        profile.id
                    ));
                }
            }
            Op::LineFeed | Op::FeedLines(_) => used = 0,
            _ => {}
        }
    }
    Ok(())
}

fn merge_text(ops: &[Op]) -> Vec<Op> {
    let mut out: Vec<Op> = Vec::new();
    for op in ops {
        if let Op::Text(text) = op {
            if text.is_empty() {
                continue;
            }
            if let Some(Op::Text(last)) = out.last_mut() {
                last.push_str(text);
                continue;
            }
        }
        out.push(op.clone());
    }
    out
}

fn collect_kinds(node: &Node, f: &mut dyn FnMut(&Node)) {
    f(node);
    if let Node::Column(container) | Node::Row(container) = node {
        for child in &container.children {
            collect_kinds(child, f);
        }
    }
}

fn node_kind(node: &Node) -> &'static str {
    match node {
        Node::Text(_) => "text",
        Node::Qr(_) => "qr",
        Node::Barcode(_) => "barcode",
        Node::Image(_) => "image",
        Node::Divider(_) => "divider",
        Node::Spacer(_) => "spacer",
        Node::Feed(_) => "feed",
        Node::Cut(_) => "cut",
        Node::Drawer(_) => "drawer",
        Node::Column(_) => "column",
        Node::Row(_) => "row",
        _ => "other",
    }
}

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

fn document_strategy() -> impl Strategy<Value = Document> {
    let barcode = prop_oneof![
        digits(12).prop_map(|body| (BarcodeKind::Ean13, check(&body))),
        digits(7).prop_map(|body| (BarcodeKind::Ean8, check(&body))),
        digits(11).prop_map(|body| (BarcodeKind::Upca, check(&body))),
        (1usize..=4)
            .prop_flat_map(|pairs| digits(2 * pairs))
            .prop_map(|body| (BarcodeKind::Itf, body)),
        proptest::string::string_regex("[0-9A-Z $%+./-]{1,12}")
            .unwrap()
            .prop_map(|body| (BarcodeKind::Code39, body)),
        proptest::string::string_regex("[!-~]{1,12}")
            .unwrap()
            .prop_map(|body| (BarcodeKind::Code128, body)),
    ];
    let content = prop_oneof![
        (printable(18), style()).prop_map(|(content, style)| DocNode::Text { content, style }),
        (
            printable(18),
            1u8..=4,
            prop_oneof![Just(Ecc::L), Just(Ecc::M), Just(Ecc::Q), Just(Ecc::H)],
            style()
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
            prop_oneof![
                Just(Hri::None),
                Just(Hri::Below),
                Just(Hri::Above),
                Just(Hri::Both)
            ],
            style()
        )
            .prop_map(|((kind, data), height, hri, style)| DocNode::Barcode {
                kind,
                data,
                height,
                hri,
                style
            }),
        style().prop_map(DocNode::Image),
        (prop_oneof![Just('-'), Just('=')], style())
            .prop_map(|(fill, style)| DocNode::Divider { fill, style }),
        style().prop_map(DocNode::Spacer),
    ]
    .boxed();
    let control = prop_oneof![
        (1u8..=3).prop_map(DocNode::Feed),
        prop_oneof![Just(CutMode::Full), Just(CutMode::Partial)].prop_map(DocNode::Cut),
        prop_oneof![Just(2u8), Just(5u8)].prop_map(DocNode::Drawer),
    ];
    let row = (style(), proptest::collection::vec(content.clone(), 1..4))
        .prop_map(|(style, children)| DocNode::Row { style, children });
    let item = prop_oneof![4 => content, 1 => row, 1 => control];
    proptest::collection::vec(item, 1..6).prop_map(|children| {
        Document::new(
            DocNode::Column {
                style: Style::default(),
                children,
            }
            .node(),
        )
    })
}
