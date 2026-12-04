//! Flexbox layout of documents.
#![cfg(feature = "builtin-profiles")]

use slipkit_core::model::{
    AlignItems, Barcode, BarcodeKind, Container, Cut, Divider, Drawer, Ecc, Feed, Font, Hri, Image,
    Justify, Length, Qr, Style, Text, TextAlign,
};
use slipkit_core::profile::{self, Profile};
use slipkit_core::{Document, Node};

use slipkit_core::layout::layout;

fn tm() -> Profile {
    profile::by_id("TM-T88V").unwrap()
}

fn text(content: &str) -> Node {
    Node::Text(Text {
        content: content.into(),
        style: Style::default(),
    })
}

fn styled(content: &str, style: Style) -> Node {
    Node::Text(Text {
        content: content.into(),
        style,
    })
}

fn column(children: Vec<Node>) -> Document {
    Document::new(Node::Column(Container {
        style: Style::default(),
        children,
    }))
}

fn content(node: &Node) -> &str {
    match node {
        Node::Text(text) => &text.content,
        _ => panic!("not text"),
    }
}

#[test]
fn column_text_stretches_to_grid() {
    let doc = column(vec![text("KOPI")]);
    let laid = layout(&doc, &tm());
    assert_eq!(laid.width, 504);
    let leaf = &laid.leaves[0];
    assert_eq!((leaf.x, leaf.y, leaf.width, leaf.height), (0, 0, 504, 30));
    assert_eq!(leaf.lines, ["KOPI"]);
    assert_eq!(leaf.style.font, Font::A);
    assert_eq!(leaf.style.size, [1, 1]);
    assert!(leaf.style.wrap);
}

#[test]
fn space_between_flushes_price_right() {
    let doc = Document::new(Node::Row(Container {
        style: Style {
            justify: Some(Justify::SpaceBetween),
            ..Default::default()
        },
        children: vec![text("Latte x2"), text("56.000")],
    }));
    let laid = layout(&doc, &tm());
    let price = &laid.leaves[1];
    assert_eq!(price.x, 432);
    assert_eq!(price.width, 72);
    assert_eq!(price.x + price.width, 504);
}

#[test]
fn long_text_wraps_at_42_columns() {
    let body: String = "0123456789".repeat(6);
    let doc = column(vec![text(&body)]);
    let laid = layout(&doc, &tm());
    let leaf = &laid.leaves[0];
    assert_eq!(leaf.width, 504);
    assert_eq!(leaf.height, 60);
    assert_eq!(leaf.lines.len(), 2);
    assert_eq!(leaf.lines[0].chars().count(), 42);
    assert_eq!(leaf.lines[0], "012345678901234567890123456789012345678901");
    assert_eq!(leaf.lines[1], "234567890123456789");
}

#[test]
fn percent_and_char_widths() {
    let doc = column(vec![
        styled(
            "A",
            Style {
                width: Some(Length::Percent(50)),
                ..Default::default()
            },
        ),
        styled(
            "B",
            Style {
                width: Some(Length::Chars(12)),
                ..Default::default()
            },
        ),
        styled(
            "C",
            Style {
                width: Some(Length::Chars(12)),
                size: Some([2, 2]),
                ..Default::default()
            },
        ),
    ]);
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].width, 252);
    assert_eq!(laid.leaves[1].width, 144);
    assert_eq!(laid.leaves[2].width, 288);
}

#[test]
fn size_two_doubles_advance() {
    let doc = column(vec![styled(
        "AB",
        Style {
            size: Some([2, 2]),
            ..Default::default()
        },
    )]);
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].height, 48);
    assert_eq!(laid.leaves[0].width, 504);
}

#[test]
fn align_self_positions_a_box() {
    let center = column(vec![styled(
        "x",
        Style {
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&center, &tm()).leaves[0].x, 246);

    let end = column(vec![styled(
        "x",
        Style {
            align_self: Some(AlignItems::End),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&end, &tm()).leaves[0].x, 492);

    let stretch = column(vec![text("x")]);
    let leaf = &layout(&stretch, &tm()).leaves[0];
    assert_eq!((leaf.x, leaf.width), (0, 504));
}

#[test]
fn align_stays_in_style_and_does_not_move_the_box() {
    let doc = column(vec![styled(
        "TOTAL",
        Style {
            width: Some(Length::Chars(12)),
            align: Some(TextAlign::Right),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm()).leaves[0];
    assert_eq!((leaf.x, leaf.width), (0, 144));
    assert_eq!(leaf.style.align, TextAlign::Right);
}

#[test]
fn inherited_text_style_and_chars() {
    // Bold, size and font inherit from a container.
    let doc = Document::new(Node::Column(Container {
        style: Style {
            bold: Some(true),
            size: Some([2, 2]),
            ..Default::default()
        },
        children: vec![text("AB")],
    }));
    let leaf = &layout(&doc, &tm()).leaves[0];
    assert!(leaf.style.bold);
    assert_eq!(leaf.style.size, [2, 2]);
    assert_eq!(leaf.height, 48);

    // Font B is 9 dots per character.
    let font_b = column(vec![styled(
        "AB",
        Style {
            font: Some(Font::B),
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&font_b, &tm()).leaves[0].width, 18);

    // Chars gap and padding use the container's own resolved font and size.
    let chars = Document::new(Node::Column(Container {
        style: Style {
            font: Some(Font::B),
            size: Some([2, 1]),
            gap: Some(Length::Chars(1)),
            ..Default::default()
        },
        children: vec![text("A"), text("B")],
    }));
    assert_eq!(layout(&chars, &tm()).leaves[1].y, 48); // 30-dot line + 18-dot gap

    let padded = Document::new(Node::Column(Container {
        style: Style {
            font: Some(Font::B),
            size: Some([2, 1]),
            padding: Some(Length::Chars(1)),
            ..Default::default()
        },
        children: vec![text("A")],
    }));
    assert_eq!(layout(&padded, &tm()).leaves[0].y, 18);

    // align_self applies to the node that carries it, not to its children.
    let not_inherited = column(vec![Node::Column(Container {
        style: Style {
            width: Some(Length::Dots(504)),
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
        children: vec![styled(
            "x",
            Style {
                width: Some(Length::Dots(100)),
                ..Default::default()
            },
        )],
    })]);
    let leaf = &layout(&not_inherited, &tm()).leaves[0];
    assert_eq!((leaf.x, leaf.width), (0, 100));
}

#[test]
fn document_order_is_preorder() {
    let doc = column(vec![
        text("a"),
        Node::Row(Container {
            style: Style::default(),
            children: vec![text("b"), text("c")],
        }),
        text("d"),
    ]);
    let laid = layout(&doc, &tm());
    let order: Vec<&str> = laid.leaves.iter().map(|leaf| content(leaf.node)).collect();
    assert_eq!(order, ["a", "b", "c", "d"]);
}

#[test]
fn divider_and_spacer_sizes() {
    let divider = column(vec![Node::Divider(Divider::default())]);
    let laid = layout(&divider, &tm());
    assert_eq!((laid.leaves[0].width, laid.leaves[0].height), (504, 30));

    let row = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![
            styled(
                "A",
                Style {
                    width: Some(Length::Dots(96)),
                    ..Default::default()
                },
            ),
            Node::Spacer(Default::default()),
            styled(
                "B",
                Style {
                    width: Some(Length::Dots(72)),
                    ..Default::default()
                },
            ),
        ],
    }));
    let laid = layout(&row, &tm());
    assert_eq!(laid.leaves[1].x, 96);
    assert_eq!(laid.leaves[1].width, 336);
    assert_eq!(laid.leaves[2].x, 432);

    let fixed_divider = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![
            Node::Divider(Divider {
                style: Style {
                    width: Some(Length::Chars(12)),
                    ..Default::default()
                },
                ..Default::default()
            }),
            styled(
                "B",
                Style {
                    width: Some(Length::Dots(72)),
                    ..Default::default()
                },
            ),
        ],
    }));
    assert_eq!(layout(&fixed_divider, &tm()).leaves[0].width, 144);

    let growing_divider = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![
            styled(
                "A",
                Style {
                    width: Some(Length::Dots(96)),
                    ..Default::default()
                },
            ),
            Node::Divider(Divider::default()),
        ],
    }));
    assert_eq!(layout(&growing_divider, &tm()).leaves[1].width, 408);
}

#[test]
fn divider_stretches_under_centered_items() {
    let doc = Document::new(Node::Column(Container {
        style: Style {
            align_items: Some(AlignItems::Center),
            ..Default::default()
        },
        children: vec![Node::Divider(Divider::default())],
    }));
    let leaf = &layout(&doc, &tm()).leaves[0];
    assert_eq!((leaf.x, leaf.width, leaf.height), (0, 504, 30));
}

#[test]
fn qr_and_barcode_sizes() {
    let qr = column(vec![Node::Qr(Qr {
        data: "hi".into(),
        module: Some(6),
        ecc: Some(Ecc::M),
        style: Style {
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
    })]);
    let leaf = &layout(&qr, &tm()).leaves[0];
    assert_eq!(
        (leaf.x, leaf.y, leaf.width, leaf.height),
        (189, 0, 126, 126)
    );

    let qr_with = |align_self| {
        column(vec![Node::Qr(Qr {
            data: "hi".into(),
            module: Some(6),
            ecc: Some(Ecc::M),
            style: Style {
                align_self,
                ..Default::default()
            },
        })])
    };
    let end_doc = qr_with(Some(AlignItems::End));
    assert_eq!(layout(&end_doc, &tm()).leaves[0].x, 378);
    let stretch_doc = qr_with(None);
    assert_eq!(layout(&stretch_doc, &tm()).leaves[0].x, 0);

    let barcode = |hri: Option<Hri>| {
        column(vec![Node::Barcode(Barcode {
            kind: BarcodeKind::Ean13,
            data: "4006381333931".into(),
            height: None,
            hri,
            style: Style::default(),
        })])
    };
    let no_hri_doc = barcode(Some(Hri::None));
    let no_hri = layout(&no_hri_doc, &tm());
    assert_eq!((no_hri.leaves[0].width, no_hri.leaves[0].height), (285, 80));
    let default_hri_doc = barcode(None);
    let default_hri = layout(&default_hri_doc, &tm());
    assert_eq!(default_hri.leaves[0].height, 104); // hri defaults to below
    let below_doc = barcode(Some(Hri::Below));
    let below = layout(&below_doc, &tm());
    assert_eq!(below.leaves[0].height, 104);
    let both_doc = barcode(Some(Hri::Both));
    let both = layout(&both_doc, &tm());
    assert_eq!(both.leaves[0].height, 128);
}

#[test]
fn barcode_style_width_wins() {
    let doc = column(vec![Node::Barcode(Barcode {
        kind: BarcodeKind::Ean13,
        data: "4006381333931".into(),
        height: None,
        hri: Some(Hri::None),
        style: Style {
            width: Some(Length::Dots(200)),
            ..Default::default()
        },
    })]);
    assert_eq!(layout(&doc, &tm()).leaves[0].width, 200);
}

#[test]
fn qr_style_width_is_ignored() {
    let doc = column(vec![Node::Qr(Qr {
        data: "hi".into(),
        module: Some(6),
        ecc: Some(Ecc::M),
        style: Style {
            width: Some(Length::Dots(300)),
            ..Default::default()
        },
    })]);
    assert_eq!(layout(&doc, &tm()).leaves[0].width, 126);
}

#[test]
fn barcode_width_estimates() {
    let width = |kind, data: &str| {
        let doc = column(vec![Node::Barcode(Barcode {
            kind,
            data: data.into(),
            height: None,
            hri: Some(Hri::None),
            style: Style::default(),
        })]);
        layout(&doc, &tm()).leaves[0].width
    };
    assert_eq!(width(BarcodeKind::Code128, "AB"), 171);
    assert_eq!(width(BarcodeKind::Code39, "AB"), 189);
    assert_eq!(width(BarcodeKind::Itf, "1234"), 135);
    assert_eq!(width(BarcodeKind::Ean8, "1234567"), 201);
}

#[test]
fn fixed_sizes_in_row() {
    let doc = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![
            styled(
                "x",
                Style {
                    width: Some(Length::Dots(480)),
                    ..Default::default()
                },
            ),
            Node::Qr(Qr {
                data: "hi".into(),
                module: Some(6),
                ecc: Some(Ecc::M),
                style: Style::default(),
            }),
            Node::Barcode(Barcode {
                kind: BarcodeKind::Ean13,
                data: "4006381333931".into(),
                height: None,
                hri: Some(Hri::None),
                style: Style::default(),
            }),
            Node::Image(Image {
                data: "AA==".into(),
                width: Some(256),
                dither: None,
                style: Style::default(),
            }),
        ],
    }));
    let laid = layout(&doc, &tm());
    // 480 + 126 + 285 + 256 > 504: only the text shrinks; fixed leaves keep their size.
    let text = &laid.leaves[0];
    assert_eq!(text.height, 126); // cross-axis stretch to the tallest item
    assert_eq!(text.width, 12);
    assert_eq!((laid.leaves[1].width, laid.leaves[1].height), (126, 126));
    assert_eq!((laid.leaves[2].width, laid.leaves[2].height), (285, 80));
    assert_eq!((laid.leaves[3].width, laid.leaves[3].height), (256, 0));
}

#[test]
fn image_width_clamp_and_zero_height() {
    let doc = column(vec![Node::Image(Image {
        data: "AA==".into(),
        width: Some(256),
        dither: None,
        style: Style::default(),
    })]);
    let leaf = &layout(&doc, &tm()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (256, 0));

    let oversized = column(vec![Node::Image(Image {
        data: "AA==".into(),
        width: Some(600),
        dither: None,
        style: Style::default(),
    })]);
    let leaf = &layout(&oversized, &tm()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (504, 0));

    let default = column(vec![Node::Image(Image {
        data: "AA==".into(),
        width: None,
        dither: None,
        style: Style::default(),
    })]);
    let leaf = &layout(&default, &tm()).leaves[0];
    assert_eq!(leaf.width, 504);
}

#[test]
fn image_style_width_is_clamped_to_grid() {
    let doc = column(vec![Node::Image(Image {
        data: "AA==".into(),
        width: None,
        dither: None,
        style: Style {
            width: Some(Length::Dots(600)),
            ..Default::default()
        },
    })]);
    assert_eq!(layout(&doc, &tm()).leaves[0].width, 504);
}

#[test]
fn image_percent_width_is_capped_by_the_grid() {
    let doc = Document::new(Node::Row(Container {
        style: Style {
            width: Some(Length::Dots(600)),
            ..Default::default()
        },
        children: vec![Node::Image(Image {
            data: "AA==".into(),
            width: None,
            dither: None,
            style: Style {
                width: Some(Length::Percent(100)),
                ..Default::default()
            },
        })],
    }));
    assert_eq!(layout(&doc, &tm()).leaves[0].width, 504);
}

#[test]
fn chars_lengths_saturate_with_extreme_metrics() {
    let mut profile = tm();
    profile.fonts[0].columns = 1;
    profile.fonts[0].cell_width = Some(65535);
    profile.media.width_dots = None;
    let doc = column(vec![styled(
        "x",
        Style {
            width: Some(Length::Chars(65535)),
            size: Some([8, 1]),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&doc, &profile).leaves[0].width, 65535);
}

#[test]
fn control_kinds_and_consecutive_controls() {
    let doc = column(vec![
        text("A"),
        Node::Cut(Cut::default()),
        Node::Drawer(Drawer::default()),
        text("B"),
    ]);
    let laid = layout(&doc, &tm());
    assert_eq!(
        (
            laid.leaves[1].y,
            laid.leaves[1].width,
            laid.leaves[1].height
        ),
        (30, 0, 0)
    );
    assert_eq!(
        (
            laid.leaves[2].y,
            laid.leaves[2].width,
            laid.leaves[2].height
        ),
        (30, 0, 0)
    );
    assert_eq!(laid.leaves[3].y, 30);
}

#[test]
fn controls_under_a_gap() {
    let doc = Document::new(Node::Column(Container {
        style: Style {
            gap: Some(Length::Dots(10)),
            ..Default::default()
        },
        children: vec![text("A"), Node::Feed(Feed { lines: 1 }), text("B")],
    }));
    let laid = layout(&doc, &tm());
    let feed = &laid.leaves[1];
    assert_eq!((feed.x, feed.y, feed.width, feed.height), (0, 30, 0, 0));
    assert_eq!(laid.leaves[2].y, 40);
    assert_eq!(laid.height, 70);
}

#[test]
fn controls_in_a_row_are_out_of_flow() {
    // Deliberately unvalidated: validation rejects controls inside a row.
    let doc = Document::new(Node::Row(Container {
        style: Style {
            justify: Some(Justify::SpaceBetween),
            ..Default::default()
        },
        children: vec![
            styled(
                "A",
                Style {
                    width: Some(Length::Dots(96)),
                    ..Default::default()
                },
            ),
            Node::Feed(Feed { lines: 1 }),
            styled(
                "B",
                Style {
                    width: Some(Length::Dots(72)),
                    ..Default::default()
                },
            ),
        ],
    }));
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[2].x + laid.leaves[2].width, 504);
    let feed = &laid.leaves[1];
    assert_eq!((feed.x, feed.width, feed.height), (0, 0, 0));
}

#[test]
fn controls_and_nesting() {
    let inner = Node::Column(Container {
        style: Style {
            padding: Some(Length::Dots(10)),
            ..Default::default()
        },
        children: vec![text("A")],
    });
    let doc = column(vec![inner, Node::Feed(Feed { lines: 1 })]);
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].y, 10);
    assert_eq!(laid.leaves[1].y, 50);
}

#[test]
fn root_control_is_emitted_at_origin() {
    let doc = Document::new(Node::Feed(Feed { lines: 1 }));
    let laid = layout(&doc, &tm());
    assert_eq!(laid.height, 0);
    assert_eq!(laid.leaves.len(), 1);
    assert_eq!(
        (
            laid.leaves[0].x,
            laid.leaves[0].y,
            laid.leaves[0].width,
            laid.leaves[0].height
        ),
        (0, 0, 0, 0)
    );
}

#[test]
fn root_offset_is_applied() {
    let doc = Document::new(styled(
        "x",
        Style {
            width: Some(Length::Percent(50)),
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
    ));
    let leaf = &layout(&doc, &tm()).leaves[0];
    assert_eq!((leaf.x, leaf.width), (126, 252));
}

#[test]
fn wrap_false_and_newlines() {
    let body: String = "0123456789".repeat(6);
    let wide = column(vec![styled(
        &body,
        Style {
            width: Some(Length::Percent(50)),
            wrap: Some(false),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&wide, &tm()).leaves[0];
    assert_eq!(leaf.width, 252);
    assert_eq!(leaf.lines.len(), 1);
    assert_eq!(leaf.lines[0].chars().count(), 60);

    let lines = column(vec![text("a\nb")]);
    let leaf = &layout(&lines, &tm()).leaves[0];
    assert_eq!(leaf.lines, ["a", "b"]);
    assert_eq!(leaf.height, 60);
}

#[test]
fn empty_and_all_control_containers() {
    let empty = Document::new(Node::Column(Container::default()));
    let laid = layout(&empty, &tm());
    assert!(laid.leaves.is_empty());
    assert_eq!(laid.height, 0);

    let control = column(vec![Node::Feed(Feed { lines: 1 })]);
    let laid = layout(&control, &tm());
    assert_eq!(laid.leaves.len(), 1);
    assert_eq!((laid.leaves[0].x, laid.leaves[0].y), (0, 0));
    assert_eq!(laid.height, 0);
}

#[test]
fn paper_clamp_and_grid_widths() {
    let mut conflicting = tm();
    conflicting.fonts[0].cell_width = None;
    conflicting.media.width_dots = Some(400);
    assert_eq!(layout(&column(vec![text("x")]), &conflicting).width, 400);

    for (id, width) in [
        ("generic-80mm", 576),
        ("generic-58mm", 384),
        ("TM-U220", 378),
        ("CT-S651", 624),
        ("AF-240", 100),
        ("NT-80-V-UL", 144),
        ("TSP800", 504),
    ] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(
            layout(&column(vec![text("x")]), &profile).width,
            width,
            "{id}"
        );
    }
}

#[test]
fn multibyte_text_counts_chars() {
    for value in ["€", "é"] {
        let doc = column(vec![styled(
            value,
            Style {
                align_self: Some(AlignItems::Center),
                ..Default::default()
            },
        )]);
        let leaf = &layout(&doc, &tm()).leaves[0];
        assert_eq!(leaf.width, 12, "{value}");
        assert_eq!(leaf.lines, [value]);
    }
}

#[test]
fn totality_clamps_public_field_values() {
    let mut zero_cells = tm();
    zero_cells.fonts[0].cell_width = Some(0);
    zero_cells.fonts[0].cell_height = Some(0);
    let zero_doc = column(vec![text("x")]);
    let zero = layout(&zero_doc, &zero_cells);
    assert_eq!(zero.width, 504);
    assert_eq!(zero.leaves[0].height, 30);

    let size_zero = column(vec![styled(
        "x",
        Style {
            size: Some([0, 0]),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&size_zero, &tm()).leaves[0].height, 30);

    let percent = column(vec![styled(
        "x",
        Style {
            width: Some(Length::Percent(200)),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&percent, &tm()).leaves[0].width, 504);

    let huge = column(vec![styled(
        "x",
        Style {
            width: Some(Length::Chars(60000)),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&huge, &tm()).leaves[0].width, 65535);

    let huge_qr = column(vec![Node::Qr(Qr {
        data: "x".repeat(5000),
        module: Some(6),
        ecc: Some(Ecc::M),
        style: Style::default(),
    })]);
    let leaf = &layout(&huge_qr, &tm()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (1062, 1062));
}

#[test]
fn row_stretch_gives_every_item_the_row_height() {
    let body: String = "0123456789".repeat(3); // 30 chars at 200 dots = 16 cols = 2 lines
    let doc = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![
            styled(
                "a",
                Style {
                    width: Some(Length::Dots(100)),
                    ..Default::default()
                },
            ),
            styled(
                &body,
                Style {
                    width: Some(Length::Dots(200)),
                    ..Default::default()
                },
            ),
        ],
    }));
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].height, 60);
    assert_eq!(laid.leaves[1].height, 60);
    assert_eq!(laid.leaves[0].lines.len(), 1);
    assert_eq!(laid.leaves[1].lines.len(), 2);
    assert_eq!(laid.leaves[0].y, 0);
}

#[test]
fn measure_constraint_truncates_to_the_box_width() {
    let body: String = "0123456789".repeat(4) + "01";
    let doc = Document::new(Node::Row(Container {
        style: Style {
            width: Some(Length::Dots(305)),
            justify: Some(Justify::Center),
            ..Default::default()
        },
        children: vec![styled(
            &body,
            Style {
                width: Some(Length::Percent(55)),
                ..Default::default()
            },
        )],
    }));
    let leaf = &layout(&doc, &tm()).leaves[0];
    assert_eq!(leaf.width, 167);
    assert_eq!(leaf.height, 120);
    assert_eq!(leaf.lines.len(), 4);
    assert_eq!(leaf.height, leaf.lines.len() as u16 * 30);
}
