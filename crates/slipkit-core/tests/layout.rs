//! Flexbox layout of documents.
#![cfg(feature = "builtin-profiles")]

use slipkit_core::model::{
    AlignItems, Barcode, BarcodeKind, Container, Cut, Divider, Drawer, Ecc, Feed, Font, Hri, Image,
    Justify, Length, Overflow, Qr, Style, Text, TextAlign,
};
use slipkit_core::profile::{self, Profile};
use slipkit_core::{Document, Node};

use slipkit_core::layout::{
    MeasuredText, TextFit, TextMeasure, TextStyle, display_width, layout, layout_with,
};

fn tm_t88v() -> Profile {
    profile::by_id("TM-T88V").unwrap()
}

/// A 203 dpi profile with a 576-dot grid.
fn tm_t20iii() -> Profile {
    profile::by_id("TM-T20III").unwrap()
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

fn column_document(children: Vec<Node>) -> Document {
    Document::new(Node::Column(Container {
        style: Style::default(),
        children,
    }))
}

fn text_content(node: &Node) -> &str {
    match node {
        Node::Text(text) => &text.content,
        _ => panic!("not text"),
    }
}

const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAANUlEQVR42u3WsQ0AMAgEsd9/abIANSLIt4DbSw0UCASyDkkTBAKBQCCQ/xFLBIFAIBDIIeQBbG/nCBAJGWAAAAAASUVORK5CYII=";

/// A 1000x1 grayscale PNG.
const BANNER1000: &str = "iVBORw0KGgoAAAANSUhEUgAAA+gAAAABCAAAAABoa9vvAAAByUlEQVR42g3BB4AIBAAAQJGVR1aeSPLZ8UaEFzJ6lPlm1pPMN8rojcy3R2+vzx5vzydpeDt6e332+IbZK9vn7lKl4hVSk4ZXSUs60pOBjLxGJgICAjKThay8Tjayk4Oc5OINchMYGJiHvLxJPvLzFgV4m4K8QyGCgoLepTBFKEoxilOCkrxHKUoTHBxchrKUozzvU4GKfEAlKlOFkJCQqnxINapTg4+oSS1qU4ePCQ0NrUs96vMJn9KAhjSiMU1oSlhYWDOa04KWtKI1n9GGtrSjPR0IDw/vSCc+pzNf0IWudKM7PehJREREL3rTh758yVf0oz8DGMjXREZGDmIwQxjKNwxjOCMYyShGExUVNYaxjGM8E5jIJCYzhal8S3R09DSmM4OZzGI2c5jLPOazgJiYmO9YyCIWs4SlLGM5K1jJKmJjY1ezhrWsYz0b2MgmNrOFrWwjLi5uOzv4np38wC5+5Cd+5hd2Ex8fv4e97GM/BzjIIX7lMEf4jYSEhKMc4zgnOMkpTnOGs5zjPImJib9zgYtc4jJXuMo1rnODmyQlJf3Bn/zF39ziNne4yz3u8w/JyckP+Jf/eMgjHvOEpzzjOS9ISUn5/yWDtPAqRgrAnQAAAABJRU5ErkJggg==";

/// A 2000x1 grayscale PNG.
const BANNER2000: &str = "iVBORw0KGgoAAAANSUhEUgAAB9AAAAABCAAAAACjlmqhAAABtElEQVR42i3BZ8AIBBQAwC8VSgjZQtlkZ0coo0KSkZLIqsjeWaFkaxIaVMiWlZGiZCvJlr33JvvHu7uEBO4hEfdyH/eTOCQhKQ/wIMl4KCQnBSl5mFSkDml4hLSkIz0ZQkYykZksPEpWsoXsPMbj5CAnuUJu8pCXfOSnQHiCghSiMEUoGopRnCcpQUlKhdKUoSzleIryVAhPU5FKVOYZng1VqEo1qvMcz4cXqEFNavEitcNL1OFl6lKP+jQIr9CQV3mNRrweGvMGTWjKmzQLzWlBS1rxFm+Hd2hNG96lLe1CezrQkU50pgtdQze604OevEev0Js+9KUf79M/DGAgH/Ahg/goDGYIQxnGcEYwMoziYz7hUz7j8/AFoxnDl4xlXBjPV3zNN3zLhDCR7/ieH5jE5DCFH5nKNKYzg5lhFrOZw0/MZV6YzwIW8jOLWByWsJRfWMav/BaWs4Lf+YOV/MmqsJo1rGUd69kQNvIXf7OJf9gc/mULW9nGdnaEnexiN/+xh71hH/s5wEEOcZgj4SjHOM4JTnIqnOYMZznHeS6Ei1ziMle4yrXwP9e5wU1ucTvcuQuuqOBfJ06i0wAAAABJRU5ErkJggg==";

#[test]
fn column_text_stretches_to_grid() {
    let doc = column_document(vec![text("KOPI")]);
    let laid = layout(&doc, &tm_t88v());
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
    let laid = layout(&doc, &tm_t88v());
    let price = &laid.leaves[1];
    assert_eq!(price.x, 432);
    assert_eq!(price.width, 72);
    assert_eq!(price.x + price.width, 504);
}

#[test]
fn long_text_wraps_at_42_columns() {
    let body: String = "0123456789".repeat(6);
    let doc = column_document(vec![text(&body)]);
    let laid = layout(&doc, &tm_t88v());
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
    let doc = column_document(vec![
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
    let laid = layout(&doc, &tm_t88v());
    assert_eq!(laid.leaves[0].width, 252);
    assert_eq!(laid.leaves[1].width, 144);
    assert_eq!(laid.leaves[2].width, 288);
}

#[test]
fn size_two_increases_the_line_advance() {
    let doc = column_document(vec![styled(
        "AB",
        Style {
            size: Some([2, 2]),
            ..Default::default()
        },
    )]);
    let laid = layout(&doc, &tm_t88v());
    assert_eq!(laid.leaves[0].height, 48);
    assert_eq!(laid.leaves[0].width, 504);
}

#[test]
fn align_self_positions_a_box() {
    let center = column_document(vec![styled(
        "x",
        Style {
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&center, &tm_t88v()).leaves[0].x, 246);

    let end = column_document(vec![styled(
        "x",
        Style {
            align_self: Some(AlignItems::End),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&end, &tm_t88v()).leaves[0].x, 492);

    let stretch = column_document(vec![text("x")]);
    let leaf = &layout(&stretch, &tm_t88v()).leaves[0];
    assert_eq!((leaf.x, leaf.width), (0, 504));
}

#[test]
fn align_stays_in_style_and_does_not_move_the_box() {
    let doc = column_document(vec![styled(
        "TOTAL",
        Style {
            width: Some(Length::Chars(12)),
            align: Some(TextAlign::Right),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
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
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert!(leaf.style.bold);
    assert_eq!(leaf.style.size, [2, 2]);
    assert_eq!(leaf.height, 48);

    // Font B is 9 dots per character.
    let font_b = column_document(vec![styled(
        "AB",
        Style {
            font: Some(Font::B),
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&font_b, &tm_t88v()).leaves[0].width, 18);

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
    assert_eq!(layout(&chars, &tm_t88v()).leaves[1].y, 48); // 30-dot line + 18-dot gap

    let padded = Document::new(Node::Column(Container {
        style: Style {
            font: Some(Font::B),
            size: Some([2, 1]),
            padding: Some(Length::Chars(1)),
            ..Default::default()
        },
        children: vec![text("A")],
    }));
    assert_eq!(layout(&padded, &tm_t88v()).leaves[0].y, 18);

    // align_self applies to the node that carries it, not to its children.
    let not_inherited = column_document(vec![Node::Column(Container {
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
    let leaf = &layout(&not_inherited, &tm_t88v()).leaves[0];
    assert_eq!((leaf.x, leaf.width), (0, 100));
}

#[test]
fn document_order_is_preorder() {
    let doc = column_document(vec![
        text("a"),
        Node::Row(Container {
            style: Style::default(),
            children: vec![text("b"), text("c")],
        }),
        text("d"),
    ]);
    let laid = layout(&doc, &tm_t88v());
    let order: Vec<&str> = laid
        .leaves
        .iter()
        .map(|leaf| text_content(leaf.node))
        .collect();
    assert_eq!(order, ["a", "b", "c", "d"]);
}

#[test]
fn divider_and_spacer_sizes() {
    let divider = column_document(vec![Node::Divider(Divider::default())]);
    let laid = layout(&divider, &tm_t88v());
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
    let laid = layout(&row, &tm_t88v());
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
    assert_eq!(layout(&fixed_divider, &tm_t88v()).leaves[0].width, 144);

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
    assert_eq!(layout(&growing_divider, &tm_t88v()).leaves[1].width, 408);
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
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.x, leaf.width, leaf.height), (0, 504, 30));
}

#[test]
fn qr_and_barcode_sizes() {
    let qr = column_document(vec![Node::Qr(Qr {
        data: "hi".into(),
        module: Some(6),
        ecc: Some(Ecc::M),
        style: Style {
            align_self: Some(AlignItems::Center),
            ..Default::default()
        },
    })]);
    let leaf = &layout(&qr, &tm_t88v()).leaves[0];
    assert_eq!(
        (leaf.x, leaf.y, leaf.width, leaf.height),
        (189, 24, 126, 126)
    );

    let qr_with = |align_self| {
        column_document(vec![Node::Qr(Qr {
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
    assert_eq!(layout(&end_doc, &tm_t88v()).leaves[0].x, 378);
    let stretch_doc = qr_with(None);
    assert_eq!(layout(&stretch_doc, &tm_t88v()).leaves[0].x, 0);

    let barcode = |hri: Option<Hri>| {
        column_document(vec![Node::Barcode(Barcode {
            kind: BarcodeKind::Ean13,
            data: "4006381333931".into(),
            height: None,
            hri,
            style: Style::default(),
        })])
    };
    let no_hri_doc = barcode(Some(Hri::None));
    let no_hri = layout(&no_hri_doc, &tm_t88v());
    assert_eq!((no_hri.leaves[0].width, no_hri.leaves[0].height), (285, 80));
    let default_hri_doc = barcode(None);
    let default_hri = layout(&default_hri_doc, &tm_t88v());
    assert_eq!(default_hri.leaves[0].height, 104); // hri defaults to below
    let below_doc = barcode(Some(Hri::Below));
    let below = layout(&below_doc, &tm_t88v());
    assert_eq!(below.leaves[0].height, 104);
    let both_doc = barcode(Some(Hri::Both));
    let both = layout(&both_doc, &tm_t88v());
    assert_eq!(both.leaves[0].height, 128);
}

#[test]
fn barcode_style_width_wins() {
    let doc = column_document(vec![Node::Barcode(Barcode {
        kind: BarcodeKind::Ean13,
        data: "4006381333931".into(),
        height: None,
        hri: Some(Hri::None),
        style: Style {
            width: Some(Length::Dots(200)),
            ..Default::default()
        },
    })]);
    assert_eq!(layout(&doc, &tm_t88v()).leaves[0].width, 200);
}

#[test]
fn qr_style_width_is_ignored() {
    let doc = column_document(vec![Node::Qr(Qr {
        data: "hi".into(),
        module: Some(6),
        ecc: Some(Ecc::M),
        style: Style {
            width: Some(Length::Dots(300)),
            ..Default::default()
        },
    })]);
    assert_eq!(layout(&doc, &tm_t88v()).leaves[0].width, 126);
}

#[test]
fn barcode_width_estimates() {
    let width = |kind, data: &str| {
        let doc = column_document(vec![Node::Barcode(Barcode {
            kind,
            data: data.into(),
            height: None,
            hri: Some(Hri::None),
            style: Style::default(),
        })]);
        layout(&doc, &tm_t88v()).leaves[0].width
    };
    assert_eq!(width(BarcodeKind::Code128, "AB"), 171);
    assert_eq!(width(BarcodeKind::Code39, "AB"), 177);
    assert_eq!(width(BarcodeKind::Itf, "1234"), 126);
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
    let laid = layout(&doc, &tm_t88v());
    // 480 + 126 + 285 + 256 > 504: only the text shrinks. Fixed leaves keep their size.
    let text = &laid.leaves[0];
    assert_eq!(text.height, 174); // cross-axis stretch to the tallest item and its margins
    assert_eq!(text.width, 12);
    assert_eq!((laid.leaves[1].width, laid.leaves[1].height), (126, 126));
    assert_eq!((laid.leaves[2].width, laid.leaves[2].height), (285, 80));
    assert_eq!((laid.leaves[3].width, laid.leaves[3].height), (256, 0));
}

#[test]
fn image_uses_its_own_dimensions() {
    let doc = column_document(vec![Node::Image(Image {
        data: LOGO.into(),
        width: None,
        dither: None,
        style: Style::default(),
    })]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (100, 50));
}

#[test]
fn image_explicit_width_derives_the_height() {
    let laid = |width| {
        let doc = column_document(vec![Node::Image(Image {
            data: LOGO.into(),
            width: Some(width),
            dither: None,
            style: Style::default(),
        })]);
        let leaf = &layout(&doc, &tm_t88v()).leaves[0];
        (leaf.width, leaf.height)
    };
    assert_eq!(laid(200), (200, 100));
    assert_eq!(laid(1000), (504, 252));
}

#[test]
fn image_unknown_data_keeps_the_placeholder() {
    let doc = column_document(vec![Node::Image(Image {
        data: "AA==".into(),
        width: Some(256),
        dither: None,
        style: Style::default(),
    })]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (256, 0));
}

#[test]
fn a_wide_banner_keeps_a_one_dot_height() {
    // Both intrinsic widths are capped to 576 first. The height then has a
    // one-dot minimum, so neither image vanishes.
    let profile = slipkit_core::profile::by_id("generic-80mm").unwrap();
    let laid = |data: &str| {
        let doc = column_document(vec![Node::Image(Image {
            data: data.into(),
            width: None,
            dither: None,
            style: Style::default(),
        })]);
        let leaf = &layout(&doc, &profile).leaves[0];
        (leaf.width, leaf.height)
    };
    assert_eq!(laid(BANNER1000), (576, 1));
    assert_eq!(laid(BANNER2000), (576, 1));
}

#[test]
fn an_image_beside_a_taller_item_keeps_its_aspect() {
    let doc = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![
            Node::Image(Image {
                data: LOGO.into(),
                width: None,
                dither: None,
                style: Style::default(),
            }),
            Node::Qr(Qr {
                data: "hi".into(),
                module: Some(6),
                ecc: Some(Ecc::M),
                style: Style::default(),
            }),
        ],
    }));
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (100, 50));
}

#[test]
fn an_image_does_not_grow_inside_a_stretched_column() {
    let doc = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![
            Node::Column(Container {
                style: Style::default(),
                children: vec![Node::Image(Image {
                    data: LOGO.into(),
                    width: None,
                    dither: None,
                    style: Style {
                        flex_grow: Some(1),
                        ..Default::default()
                    },
                })],
            }),
            Node::Qr(Qr {
                data: "hi".into(),
                module: Some(6),
                ecc: Some(Ecc::M),
                style: Style::default(),
            }),
        ],
    }));
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (100, 50));
}

#[test]
fn style_width_wins_over_the_image_width() {
    let doc = column_document(vec![Node::Image(Image {
        data: LOGO.into(),
        width: Some(200),
        dither: None,
        style: Style {
            width: Some(Length::Dots(100)),
            ..Default::default()
        },
    })]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (100, 50));
}

#[test]
fn a_zero_width_image_draws_nothing() {
    let doc = column_document(vec![Node::Image(Image {
        data: LOGO.into(),
        width: None,
        dither: None,
        style: Style {
            width: Some(Length::Dots(0)),
            ..Default::default()
        },
    })]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (0, 0));
}

#[test]
fn a_centered_image_stays_centered() {
    let doc = Document::new(Node::Column(Container {
        style: Style {
            align_items: Some(AlignItems::Center),
            ..Default::default()
        },
        children: vec![Node::Image(Image {
            data: LOGO.into(),
            width: None,
            dither: None,
            style: Style::default(),
        })],
    }));
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.x, leaf.width, leaf.height), (202, 100, 50));
}

#[test]
fn an_end_aligned_row_image_sits_at_the_bottom() {
    let doc = Document::new(Node::Row(Container {
        style: Style {
            align_items: Some(AlignItems::End),
            ..Default::default()
        },
        children: vec![
            Node::Image(Image {
                data: LOGO.into(),
                width: None,
                dither: None,
                style: Style::default(),
            }),
            Node::Qr(Qr {
                data: "hi".into(),
                module: Some(6),
                ecc: Some(Ecc::M),
                style: Style::default(),
            }),
        ],
    }));
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.y, leaf.width, leaf.height), (124, 100, 50));
}

#[test]
fn image_style_width_is_clamped_to_grid() {
    let doc = column_document(vec![Node::Image(Image {
        data: LOGO.into(),
        width: None,
        dither: None,
        style: Style {
            width: Some(Length::Dots(600)),
            ..Default::default()
        },
    })]);
    let laid = layout(&doc, &tm_t88v());
    assert_eq!((laid.leaves[0].width, laid.leaves[0].height), (504, 252));
}

#[test]
fn image_percent_width_is_capped_by_the_grid() {
    let doc = Document::new(Node::Row(Container {
        style: Style {
            width: Some(Length::Dots(600)),
            ..Default::default()
        },
        children: vec![Node::Image(Image {
            data: LOGO.into(),
            width: None,
            dither: None,
            style: Style {
                width: Some(Length::Percent(100)),
                ..Default::default()
            },
        })],
    }));
    let laid = layout(&doc, &tm_t88v());
    assert_eq!((laid.leaves[0].width, laid.leaves[0].height), (504, 252));
}

#[test]
fn chars_lengths_saturate_with_extreme_metrics() {
    let mut profile = tm_t88v();
    profile.fonts[0].columns = 1;
    profile.fonts[0].cell_width = Some(65535);
    profile.media.width_dots = None;
    let doc = column_document(vec![styled(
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
    let doc = column_document(vec![
        text("A"),
        Node::Cut(Cut::default()),
        Node::Drawer(Drawer::default()),
        text("B"),
    ]);
    let laid = layout(&doc, &tm_t88v());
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
    let laid = layout(&doc, &tm_t88v());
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
    let laid = layout(&doc, &tm_t88v());
    assert_eq!(laid.leaves[2].x + laid.leaves[2].width, 504);
    let feed = &laid.leaves[1];
    assert_eq!((feed.x, feed.width, feed.height), (0, 0, 0));
}

#[test]
fn control_after_a_nested_container_sits_below_it() {
    let inner = Node::Column(Container {
        style: Style {
            padding: Some(Length::Dots(10)),
            ..Default::default()
        },
        children: vec![text("A")],
    });
    let doc = column_document(vec![inner, Node::Feed(Feed { lines: 1 })]);
    let laid = layout(&doc, &tm_t88v());
    assert_eq!(laid.leaves[0].y, 10);
    assert_eq!(laid.leaves[1].y, 50);
}

#[test]
fn root_control_is_emitted_at_origin() {
    let doc = Document::new(Node::Feed(Feed { lines: 1 }));
    let laid = layout(&doc, &tm_t88v());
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
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!((leaf.x, leaf.width), (126, 252));
}

#[test]
fn wrap_false_and_newlines() {
    let body: String = "0123456789".repeat(6);
    let wide = column_document(vec![styled(
        &body,
        Style {
            width: Some(Length::Percent(50)),
            wrap: Some(false),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&wide, &tm_t88v()).leaves[0];
    assert_eq!(leaf.width, 252);
    assert_eq!(leaf.lines.len(), 1);
    assert_eq!(leaf.lines[0].chars().count(), 60);

    let lines = column_document(vec![text("a\nb")]);
    let leaf = &layout(&lines, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines, ["a", "b"]);
    assert_eq!(leaf.height, 60);
}

#[test]
fn empty_and_control_only_containers() {
    let empty = Document::new(Node::Column(Container::default()));
    let laid = layout(&empty, &tm_t88v());
    assert!(laid.leaves.is_empty());
    assert_eq!(laid.height, 0);

    let control = column_document(vec![Node::Feed(Feed { lines: 1 })]);
    let laid = layout(&control, &tm_t88v());
    assert_eq!(laid.leaves.len(), 1);
    assert_eq!((laid.leaves[0].x, laid.leaves[0].y), (0, 0));
    assert_eq!(laid.height, 0);
}

#[test]
fn paper_clamp_and_grid_widths() {
    let mut conflicting = tm_t88v();
    conflicting.fonts[0].cell_width = None;
    conflicting.media.width_dots = Some(400);
    assert_eq!(
        layout(&column_document(vec![text("x")]), &conflicting).width,
        400
    );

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
            layout(&column_document(vec![text("x")]), &profile).width,
            width,
            "{id}"
        );
    }
}

#[test]
fn multibyte_text_counts_chars() {
    for value in ["€", "é"] {
        let doc = column_document(vec![styled(
            value,
            Style {
                align_self: Some(AlignItems::Center),
                ..Default::default()
            },
        )]);
        let leaf = &layout(&doc, &tm_t88v()).leaves[0];
        assert_eq!(leaf.width, 12, "{value}");
        assert_eq!(leaf.lines, [value]);
    }
}

#[test]
fn totality_clamps_public_field_values() {
    let mut zero_cells = tm_t88v();
    zero_cells.fonts[0].cell_width = Some(0);
    zero_cells.fonts[0].cell_height = Some(0);
    let zero_doc = column_document(vec![text("x")]);
    let zero = layout(&zero_doc, &zero_cells);
    assert_eq!(zero.width, 504);
    assert_eq!(zero.leaves[0].height, 30);

    let size_zero = column_document(vec![styled(
        "x",
        Style {
            size: Some([0, 0]),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&size_zero, &tm_t88v()).leaves[0].height, 30);

    let percent = column_document(vec![styled(
        "x",
        Style {
            width: Some(Length::Percent(200)),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&percent, &tm_t88v()).leaves[0].width, 504);

    let huge = column_document(vec![styled(
        "x",
        Style {
            width: Some(Length::Chars(60000)),
            ..Default::default()
        },
    )]);
    assert_eq!(layout(&huge, &tm_t88v()).leaves[0].width, 65535);

    let huge_qr = column_document(vec![Node::Qr(Qr {
        data: "x".repeat(5000),
        module: Some(6),
        ecc: Some(Ecc::M),
        style: Style::default(),
    })]);
    let leaf = &layout(&huge_qr, &tm_t88v()).leaves[0];
    assert_eq!((leaf.width, leaf.height), (1062, 1062));
}

#[test]
fn row_stretch_gives_every_item_the_row_height() {
    let body: String = "0123456789".repeat(3); // 30 chars at 200 dots = 16 columns = 2 lines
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
    let laid = layout(&doc, &tm_t88v());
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
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.width, 167);
    assert_eq!(leaf.height, 120);
    assert_eq!(leaf.lines.len(), 4);
    assert_eq!(leaf.height, leaf.lines.len() as u32 * 30);
}

#[test]
fn display_width_counts_display_cells() {
    use slipkit_core::layout::display_width;
    assert_eq!(display_width(""), 0);
    assert_eq!(display_width("ABCDE"), 5);
    assert_eq!(display_width("漢字"), 4);
    assert_eq!(display_width("é"), 1);
    assert_eq!(display_width("e\u{301}"), 1);
    assert_eq!(display_width("👩‍🔬"), 2);
    assert_eq!(display_width("©\u{FE0F}"), 2);
    assert_eq!(display_width("1\u{FE0F}\u{20E3}"), 2);
    assert_eq!(display_width("لا"), 1);
    assert_eq!(display_width("\t"), 1);
}

#[test]
fn wide_characters_wrap_by_cells() {
    let doc = column_document(vec![styled(
        "漢字漢字漢字",
        Style {
            width: Some(Length::Dots(72)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines, ["漢字漢", "字漢字"]);
}

#[test]
fn a_narrow_no_break_space_does_not_break() {
    for (columns, expected) in [
        (8u16, ["Rp\u{202F}12.50", "0"].as_slice()),
        (9, ["Rp\u{202F}12.500"].as_slice()),
    ] {
        let doc = column_document(vec![styled(
            "Rp\u{202F}12.500",
            Style {
                width: Some(Length::Chars(columns)),
                ..Default::default()
            },
        )]);
        let leaf = &layout(&doc, &tm_t88v()).leaves[0];
        assert_eq!(leaf.lines, expected);
        for line in &leaf.lines {
            assert!(!line.contains(' '), "{line:?} holds a space");
            assert!(!line.ends_with('\u{202F}'), "{line:?} ends at U+202F");
        }
    }
}

#[test]
fn emoji_presentation_sequences_wrap_by_cells() {
    // 30 "©️" clusters, 60 display cells. A 132-dot box holds 11 cells,
    // so each line holds five clusters and ten display cells: six lines.
    let content = "©\u{FE0F}".repeat(30);
    let doc = column_document(vec![styled(
        &content,
        Style {
            width: Some(Length::Dots(132)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines.len(), 6);
    for line in &leaf.lines {
        assert!(slipkit_core::layout::display_width(line) * 12 <= 132);
    }
    assert_eq!(leaf.lines.concat(), content);
}

#[test]
fn a_family_emoji_is_not_split() {
    let doc = column_document(vec![styled(
        "👨‍👩‍👧",
        Style {
            width: Some(Length::Dots(24)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines, ["👨‍👩‍👧"]);
}

#[test]
fn a_keycap_is_not_split() {
    let doc = column_document(vec![styled(
        "1\u{FE0F}\u{20E3}",
        Style {
            width: Some(Length::Dots(24)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines, ["1\u{FE0F}\u{20E3}"]);
}

#[test]
fn a_wide_mark_moves_with_its_base_to_the_next_line() {
    let doc = column_document(vec![styled(
        "AB1\u{FE0F}\u{20E3}",
        Style {
            width: Some(Length::Dots(36)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines, ["AB", "1\u{FE0F}\u{20E3}"]);
}

#[test]
fn a_family_emoji_after_text_moves_as_one_unit() {
    let doc = column_document(vec![styled(
        "AB👨‍👩‍👧",
        Style {
            width: Some(Length::Dots(36)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines, ["AB", "👨‍👩‍👧"]);
}

#[test]
fn combining_clusters_split_between_clusters() {
    let content = "e\u{301}e\u{301}e\u{301}";
    let doc = column_document(vec![styled(
        content,
        Style {
            width: Some(Length::Dots(24)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines, ["e\u{301}e\u{301}", "e\u{301}"]);
    assert_eq!(leaf.lines.concat(), content);
}

#[test]
fn lam_alef_clusters_split_between_clusters() {
    let content = "لالالا";
    let doc = column_document(vec![styled(
        content,
        Style {
            width: Some(Length::Dots(24)),
            ..Default::default()
        },
    )]);
    let leaf = &layout(&doc, &tm_t88v()).leaves[0];
    assert_eq!(leaf.lines.concat(), content);
    for line in &leaf.lines {
        assert!(slipkit_core::layout::display_width(line) <= 2);
    }
}

/// A measurer that records every request and wraps by character count.
struct StubMeasurer {
    calls: std::cell::RefCell<Vec<(String, TextFit, bool)>>,
    line_height: u16,
    /// Whether to report the reserve times the text height. When false the
    /// reserve is reported as is, as a measurer whose metrics do not divide by
    /// the height would.
    scale_line_height: bool,
}

impl Default for StubMeasurer {
    fn default() -> Self {
        Self {
            calls: Default::default(),
            line_height: 0,
            scale_line_height: true,
        }
    }
}

impl TextMeasure for StubMeasurer {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        _profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText {
        self.calls
            .borrow_mut()
            .push((text.to_owned(), fit, style.wrap));
        let unit = 10 * u16::from(style.size[0]);
        let box_height = if self.scale_line_height {
            self.line_height * u16::from(style.size[1])
        } else {
            self.line_height
        };
        let paragraphs = || text.lines().map(str::to_owned).collect::<Vec<_>>();
        let lines = if !style.wrap {
            paragraphs()
        } else {
            match fit {
                TextFit::MaxContent => paragraphs(),
                TextFit::MinContent => text
                    .split_whitespace()
                    .max_by_key(|word| word.chars().count())
                    .map(|word| vec![word.to_owned()])
                    .unwrap_or_default(),
                TextFit::Width(width) => {
                    let mut lines: Vec<String> = Vec::new();
                    let mut current = String::new();
                    for word in text.split_whitespace() {
                        let candidate = if current.is_empty() {
                            word.to_owned()
                        } else {
                            format!("{current} {word}")
                        };
                        let candidate_width = candidate.chars().count() as u16 * unit;
                        if !current.is_empty() && candidate_width > width {
                            lines.push(current);
                            current = word.to_owned();
                        } else {
                            current = candidate;
                        }
                    }
                    if !current.is_empty() {
                        lines.push(current);
                    }
                    lines
                }
            }
        };
        MeasuredText {
            width: lines
                .iter()
                .map(|line| line.chars().count() as u16 * unit)
                .max()
                .unwrap_or(0),
            lines,
            line_height: box_height,
        }
    }
}

fn fits(stub: &StubMeasurer) -> Vec<TextFit> {
    stub.calls.borrow().iter().map(|(_, fit, _)| *fit).collect()
}

fn shaped_box(content: &str, width: u16) -> Document {
    column_document(vec![styled(
        content,
        Style {
            width: Some(Length::Dots(width)),
            ..Default::default()
        },
    )])
}

#[test]
fn shaped_text_wraps_at_spaces_and_reserves_the_line_box() {
    let doc = shaped_box("مرحبا بالعالم", 100);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    let leaf = &laid.leaves[0];

    assert_eq!(leaf.lines, ["مرحبا", "بالعالم"]);
    assert_eq!(leaf.line_box, 34);
    assert_eq!(leaf.line_height, 34);
    assert_eq!(leaf.height, 68);
    assert!(fits(&stub).contains(&TextFit::Width(100)));
}

#[test]
fn a_one_line_shaped_leaf_is_as_tall_as_a_latin_one() {
    for (profile, stride) in [(tm_t20iii(), 34), (tm_t88v(), 30)] {
        let stub = StubMeasurer {
            line_height: 26,
            ..Default::default()
        };
        let shaped_document = column_document(vec![text("مرحبا")]);
        let shaped = layout_with(&shaped_document, &profile, &stub);
        let latin_document = column_document(vec![text("Hello")]);
        let latin = layout(&latin_document, &profile);
        assert_eq!(shaped.leaves[0].height, stride);
        assert_eq!(shaped.leaves[0].height, latin.leaves[0].height);
    }
}

#[test]
fn min_and_max_content_reach_the_measurer_with_their_fit() {
    let row = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![text("مرحبا بالعالم")],
    }));
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    layout_with(&row, &tm_t20iii(), &stub);

    let seen = fits(&stub);
    assert!(
        seen.contains(&TextFit::MinContent),
        "no minimum content request: {seen:?}"
    );
    assert!(
        seen.contains(&TextFit::MaxContent),
        "no maximum content request: {seen:?}"
    );
}

#[test]
fn an_unbreakable_shaped_run_clamps_to_the_grid() {
    let run = format!("م{}", "a".repeat(59));
    let row = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![text(&run)],
    }));
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&row, &tm_t20iii(), &stub);
    assert_eq!(laid.width, 576);
    assert_eq!(laid.leaves[0].width, 576);
    assert_eq!(laid.leaves[0].lines.len(), 1);

    let centered = Document::new(Node::Column(Container {
        style: Style {
            align_items: Some(AlignItems::Center),
            ..Default::default()
        },
        children: vec![text(&run)],
    }));
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&centered, &tm_t20iii(), &stub);
    assert_eq!(laid.leaves[0].width, 576);
    assert_eq!(laid.leaves[0].lines.len(), 1);
}

#[test]
fn every_line_of_a_shaped_paragraph_stays_in_one_leaf() {
    let doc = shaped_box("Total 12.500 مرحبا", 100);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);

    assert_eq!(laid.leaves.len(), 1);
    assert_eq!(laid.leaves[0].lines, ["Total", "12.500", "مرحبا"]);
    for (content, _, _) in stub.calls.borrow().iter() {
        assert_eq!(content, "Total 12.500 مرحبا");
    }
}

#[test]
fn shaped_text_without_wrapping_keeps_its_paragraph() {
    let doc = column_document(vec![styled(
        "مرحبا بالعالم",
        Style {
            width: Some(Length::Dots(100)),
            wrap: Some(false),
            ..Default::default()
        },
    )]);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);

    // The paragraph is wider than the box, so wrapping would produce two lines.
    assert_eq!(laid.leaves[0].lines, ["مرحبا بالعالم"]);
    assert_eq!(laid.leaves[0].line_box, 34);
    assert!(!stub.calls.borrow().is_empty());
    assert!(stub.calls.borrow().iter().all(|(_, _, wrap)| !wrap));

    // A row asks for minimum and maximum content; both keep the paragraph.
    let row = Document::new(Node::Row(Container {
        style: Style::default(),
        children: vec![styled(
            "مرحبا بالعالم",
            Style {
                wrap: Some(false),
                ..Default::default()
            },
        )],
    }));
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&row, &tm_t20iii(), &stub);
    assert_eq!(laid.leaves[0].lines, ["مرحبا بالعالم"]);

    let calls = stub.calls.borrow();
    for fit in [TextFit::MinContent, TextFit::MaxContent] {
        let mut seen = false;
        for (content, requested, wrap) in calls.iter() {
            if *requested != fit {
                continue;
            }
            seen = true;
            assert_eq!(content.as_str(), "مرحبا بالعالم");
            assert!(!*wrap, "{fit:?} lost wrap: false");
        }
        assert!(seen, "{fit:?} was not requested");
    }
}

#[test]
fn layout_stays_cell_based_for_shaped_text() {
    let doc = column_document(vec![text("مرحبا بالعالم")]);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout(&doc, &tm_t20iii());

    assert!(stub.calls.borrow().is_empty());
    assert_eq!(laid.leaves[0].lines, ["مرحبا بالعالم"]);
    assert_eq!(laid.leaves[0].line_box, 24);
    assert_eq!(laid.leaves[0].line_height, 34);
}

#[test]
fn latin_text_with_a_measurer_stays_cell_text() {
    let doc = column_document(vec![text("Hello")]);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    let leaf = &laid.leaves[0];

    assert!(stub.calls.borrow().is_empty());
    assert_eq!(leaf.lines, ["Hello"]);
    assert_eq!((leaf.line_box, leaf.line_height), (24, 34));
    assert_eq!(leaf, &layout(&doc, &tm_t20iii()).leaves[0]);
}

#[test]
fn magnified_shaped_text_uses_the_box_and_the_profile_advance() {
    let doc = column_document(vec![styled(
        "مرحبا",
        Style {
            size: Some([2, 2]),
            ..Default::default()
        },
    )]);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    let leaf = &laid.leaves[0];

    assert_eq!(leaf.line_box, 68);
    assert_eq!(leaf.line_height, 68);
    assert_eq!(leaf.height, 68);
}

#[test]
fn magnified_shaped_boxes_scale_the_size_one_stride() {
    // At 203 dpi the size-one stride is 34 dots and at 180 dpi it is 30, so
    // sizes 2 and 3 need 68 and 102, or 60 and 90, whichever font is set.
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let cases: [(Profile, u16, u16); 2] = [(tm_t20iii(), 68, 102), (tm_t88v(), 60, 90)];
    for (profile, two, three) in cases {
        for font in [Font::A, Font::B] {
            for (size, expected) in [(2u8, two), (3, three)] {
                let doc = column_document(vec![styled(
                    "مرحبا",
                    Style {
                        size: Some([1, size]),
                        font: Some(font),
                        ..Default::default()
                    },
                )]);
                let laid = layout_with(&doc, &profile, &stub);
                let leaf = &laid.leaves[0];
                assert_eq!(
                    (leaf.line_box, leaf.line_height, leaf.height),
                    (expected, expected, u32::from(expected)),
                    "{font:?} at size {size} on {}",
                    profile.id
                );
            }
        }
    }
}

#[test]
fn a_reserve_taller_than_the_advance_scales_from_its_size_one_height() {
    // The reserve divides exactly by the height, so the size-one reserve is 40
    // and the stride stays the reserve. The test below pins the rounding up.
    let stub = StubMeasurer {
        line_height: 40,
        ..Default::default()
    };
    let doc = column_document(vec![styled(
        "مرحبا",
        Style {
            size: Some([1, 2]),
            ..Default::default()
        },
    )]);
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    let leaf = &laid.leaves[0];

    assert_eq!((leaf.line_box, leaf.line_height, leaf.height), (80, 80, 80));
}

#[test]
fn a_reserve_that_is_not_a_multiple_of_the_height_rounds_up() {
    // The measurer reports 81 dots at height 2. Layout must round the size-one
    // reserve up to 41, so the box is never smaller than the reported 81.
    let stub = StubMeasurer {
        line_height: 81,
        scale_line_height: false,
        ..Default::default()
    };
    let doc = column_document(vec![styled(
        "مرحبا",
        Style {
            size: Some([1, 2]),
            ..Default::default()
        },
    )]);
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    let leaf = &laid.leaves[0];

    assert_eq!((leaf.line_box, leaf.line_height, leaf.height), (82, 82, 82));
}

#[test]
fn a_zero_line_box_becomes_the_stride() {
    let doc = column_document(vec![text("مرحبا")]);
    let stub = StubMeasurer::default();
    let laid = layout_with(&doc, &tm_t20iii(), &stub);

    assert_eq!(laid.leaves[0].line_box, 34);
    assert_eq!(laid.leaves[0].line_height, 34);
}

#[test]
fn shaped_measure_calls_are_constant_across_layouts() {
    let doc = shaped_box("مرحبا بالعالم", 100);
    let mut expected = None;
    for _ in 0..3 {
        let stub = StubMeasurer {
            line_height: 26,
            ..Default::default()
        };
        layout_with(&doc, &tm_t20iii(), &stub);
        let count = stub.calls.borrow().len();
        assert!(count >= 2, "measure and emit must both call the measurer");
        match expected {
            Some(expected) => assert_eq!(count, expected),
            None => expected = Some(count),
        }
    }
}

#[test]
fn a_column_of_2100_lines_places_every_line() {
    let children = (0..2100).map(|i| text(&format!("line {i}"))).collect();
    let doc = column_document(children);
    let laid = layout(&doc, &tm_t20iii());
    let ys: Vec<u32> = laid.leaves.iter().map(|leaf| leaf.y).collect();
    assert!(ys.windows(2).all(|w| w[1] > w[0]));
    assert_eq!(*ys.last().unwrap(), 2099 * 34);
    assert_eq!(laid.height, 2100 * 34);
}

#[test]
fn a_layout_below_the_exact_height_limit_keeps_the_value() {
    let children = (0..256).map(|_| text("x")).collect();
    let doc = Document::new(Node::Column(Container {
        style: Style {
            gap: Some(Length::Dots(65_535)),
            ..Default::default()
        },
        children,
    }));
    assert_eq!(layout(&doc, &tm_t20iii()).height, 16_720_129);
}

fn pos() -> Profile {
    profile::by_id("POS-5890").unwrap()
}

#[test]
fn a_qr_in_a_column_has_vertical_margins_only() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"qr","data":"hi","module":6}]}}"#;
    let document = Document::from_json(json).unwrap();
    let laid = layout(&document, &pos());
    let leaf = &laid.leaves[0];
    assert_eq!((leaf.x, leaf.y, leaf.width, leaf.height), (0, 24, 126, 126));
}

#[test]
fn a_qr_after_text_has_a_left_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"Pay"},
        {"type":"qr","data":"hi","module":6}]}}"#;
    let document = Document::from_json(json).unwrap();
    assert_eq!(layout(&document, &pos()).leaves[1].x, 36 + 24);
}

#[test]
fn a_qr_before_text_has_a_right_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"qr","data":"hi","module":6},
        {"type":"text","content":"Pay"}]}}"#;
    let document = Document::from_json(json).unwrap();
    let laid = layout(&document, &pos());
    let leaves = &laid.leaves;
    assert_eq!(leaves[0].x, 0);
    assert_eq!(leaves[1].x, 126 + 24);
}

#[test]
fn a_single_code_row_has_no_side_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"qr","data":"hi","module":6}]}}"#;
    let document = Document::from_json(json).unwrap();
    assert_eq!(layout(&document, &pos()).leaves[0].x, 0);
}

#[test]
fn a_barcode_in_a_column_has_no_margin() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"barcode","kind":"code128","data":"ABC"}]}}"#;
    let document = Document::from_json(json).unwrap();
    assert_eq!(layout(&document, &pos()).leaves[0].x, 0);
}

#[test]
fn an_ean13_keeps_its_table_margins() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"A"},
        {"type":"barcode","kind":"ean13","data":"5901234123457"},
        {"type":"text","content":"B"}]}}"#;
    let document = Document::from_json(json).unwrap();
    let laid = layout(&document, &pos());
    let leaves = &laid.leaves;
    assert_eq!((leaves[1].x, leaves[1].width), (12 + 33, 285));
    assert_eq!(leaves[2].x, 12 + 33 + 285 + 21);
}

#[test]
fn a_code_between_text_siblings_gets_ten_modules_each_side() {
    for (kind, data, width) in [
        ("code128", "ABC", 204u16),
        ("code39", "AB", 177),
        ("itf", "1234", 126),
    ] {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"text","content":"A"}},
            {{"type":"barcode","kind":"{kind}","data":"{data}"}},
            {{"type":"text","content":"B"}}]}}}}"#
        );
        let document = Document::from_json(&json).unwrap();
        let laid = layout(&document, &pos());
        let leaves = &laid.leaves;
        assert_eq!((leaves[1].x, leaves[1].width), (12 + 30, width), "{kind}");
        assert_eq!(leaves[2].x, 12 + 30 + width + 30, "{kind}");
    }
}

#[test]
fn a_spacer_sibling_gives_no_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"spacer","style":{"width":24}},
        {"type":"barcode","kind":"code128","data":"ABC"}]}}"#;
    let document = Document::from_json(json).unwrap();
    assert_eq!(layout(&document, &pos()).leaves[1].x, 24);
}

#[test]
fn ean8_and_upca_keep_their_table_margins() {
    for (kind, data, left, right, width) in [
        ("ean8", "96385074", 21u16, 21u16, 201u16),
        ("upca", "123456789012", 27, 27, 285),
    ] {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"text","content":"A"}},
            {{"type":"barcode","kind":"{kind}","data":"{data}"}},
            {{"type":"text","content":"B"}}]}}}}"#
        );
        let document = Document::from_json(&json).unwrap();
        let laid = layout(&document, &pos());
        let leaves = &laid.leaves;
        assert_eq!((leaves[1].x, leaves[1].width), (12 + left, width), "{kind}");
        assert_eq!(leaves[2].x, 12 + left + width + right, "{kind}");
    }
}

#[test]
fn a_nested_column_keeps_the_row_side_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"column","children":[{"type":"qr","data":"hi","module":6}]},
        {"type":"column","children":[{"type":"text","content":"Total"}]}]}}"#;
    let document = Document::from_json(json).unwrap();
    let laid = layout(&document, &pos());
    let leaves = &laid.leaves;
    assert_eq!(leaves[0].x, 0);
    assert_eq!(leaves[1].x, 126 + 24);
}

#[test]
fn a_reversed_nested_column_keeps_the_left_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"column","children":[{"type":"text","content":"Total"}]},
        {"type":"column","children":[{"type":"qr","data":"hi","module":6}]}]}}"#;
    let document = Document::from_json(json).unwrap();
    assert_eq!(layout(&document, &pos()).leaves[1].x, 60 + 24);
}

#[test]
fn an_outer_row_sibling_reserves_both_sides() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"Pay"},
        {"type":"row","children":[
            {"type":"qr","data":"hi","module":6},
            {"type":"text","content":"x"}]}]}}"#;
    let document = Document::from_json(json).unwrap();
    let laid = layout(&document, &pos());
    let leaves = &laid.leaves;
    assert_eq!(leaves[1].x, 36 + 24);
    assert_eq!(leaves[2].x, 36 + 24 + 126 + 24);
}

#[test]
fn a_row_with_enough_room_keeps_its_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"A"},
        {"type":"qr","data":"hi","module":1}]}}"#;
    let document = Document::from_json(json).unwrap();
    assert_eq!(layout(&document, &pos()).leaves[1].x, 12 + 4);
}

#[test]
fn a_qr_above_a_barcode_keeps_vertical_space() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"qr","data":"hi","module":6},
        {"type":"barcode","kind":"code128","data":"ABC"}]}}"#;
    let document = Document::from_json(json).unwrap();
    let laid = layout(&document, &pos());
    let leaves = &laid.leaves;
    assert!(leaves[1].y >= leaves[0].y + leaves[0].height + 24);
}

#[test]
fn a_nested_row_keeps_the_outer_right_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"row","children":[{"type":"qr","data":"hi","module":6}]},
        {"type":"text","content":"Pay"}]}}"#;
    let document = Document::from_json(json).unwrap();
    let laid = layout(&document, &pos());
    let leaves = &laid.leaves;
    assert_eq!(leaves[0].x, 0);
    assert_eq!(leaves[1].x, 126 + 24);
}

#[test]
fn a_barcode_after_text_keeps_only_its_left_margin() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"A"},
        {"type":"barcode","kind":"ean13","data":"5901234123457"}]}}"#;
    let document = Document::from_json(json).unwrap();
    assert_eq!(layout(&document, &pos()).leaves[1].x, 12 + 33);
}

fn shaped_box_overflow(content: &str, width: u16, overflow: Overflow) -> Document {
    column_document(vec![styled(
        content,
        Style {
            width: Some(Length::Dots(width)),
            overflow: Some(overflow),
            ..Default::default()
        },
    )])
}

#[test]
fn a_trimmed_rtl_line_keeps_its_logical_prefix_and_marker() {
    let doc = shaped_box_overflow("مرحبا بالعالم", 60, Overflow::Ellipsis);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    let line = &laid.leaves[0].lines[0];
    assert!(line.starts_with("مرح"));
    assert!(line.ends_with("..."));
    assert!(display_width(line) * 10 <= 60);
    let calls = stub.calls.borrow();
    assert!(calls.iter().any(|(text, _, _)| text == line));
    assert!(
        calls
            .iter()
            .all(|(text, _, _)| text.len() <= "مرحبا بالعالم".len() + 3)
    );
}

#[test]
fn a_clipped_rtl_line_keeps_its_logical_prefix() {
    let doc = shaped_box_overflow("مرحبا بالعالم", 60, Overflow::Clip);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    assert_eq!(laid.leaves[0].lines, ["مرحبا "]);
    assert!(laid.leaves[0].truncated);
}

#[test]
fn a_shaped_ellipsis_falls_back_to_a_shorter_marker() {
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    for (width, line) in [(30, "..."), (20, ".."), (10, ".")] {
        let doc = shaped_box_overflow("مرحبا", width, Overflow::Ellipsis);
        let laid = layout_with(&doc, &tm_t20iii(), &stub);
        assert_eq!(laid.leaves[0].lines, [line], "{width}");
    }
}

struct NonMonotonic {
    measured: std::cell::RefCell<Vec<String>>,
}

impl TextMeasure for NonMonotonic {
    fn measure_shaped(
        &self,
        text: &str,
        _style: &TextStyle,
        _profile: &Profile,
        _fit: TextFit,
    ) -> MeasuredText {
        self.measured.borrow_mut().push(text.to_owned());
        let width = match text {
            // Three characters measure wider than five, so the widths are not
            // monotonic in prefix length.
            "مرح" => 30,
            "مرحبا" => 10,
            _ => 10 * u16::try_from(text.chars().count()).unwrap_or(u16::MAX),
        };
        MeasuredText {
            width,
            lines: vec![text.to_owned()],
            line_height: 26,
        }
    }
}

#[test]
fn a_non_monotonic_measurer_still_yields_a_line_that_fits() {
    let measurer = NonMonotonic {
        measured: std::cell::RefCell::new(Vec::new()),
    };
    let doc = shaped_box_overflow("مرحباX", 35, Overflow::Clip);
    let laid = layout_with(&doc, &tm_t20iii(), &measurer);
    let line = &laid.leaves[0].lines[0];
    assert_eq!(line, "مرحبا");
    {
        let measured = measurer.measured.borrow();
        assert!(measured.iter().any(|text| text == "مرح"));
        assert!(measured.iter().any(|text| text == "مرحبا"));
    }
    assert!(
        measurer
            .measure_shaped(
                line,
                &TextStyle::default(),
                &tm_t20iii(),
                TextFit::MaxContent
            )
            .width
            <= 35
    );
}

#[test]
fn a_shaped_line_that_fits_exactly_is_kept_whole() {
    for overflow in [Overflow::Clip, Overflow::Ellipsis] {
        let doc = shaped_box_overflow("مرحبا", 50, overflow);
        let stub = StubMeasurer {
            line_height: 26,
            ..Default::default()
        };
        let laid = layout_with(&doc, &tm_t20iii(), &stub);
        assert_eq!(laid.leaves[0].lines, ["مرحبا"], "{overflow:?}");
        assert!(!laid.leaves[0].truncated, "{overflow:?}");
    }
}

#[test]
fn a_shaped_ellipsis_trims_the_space_before_the_marker_at_95_dots() {
    let doc = shaped_box_overflow("مرحبا بالعالم", 95, Overflow::Ellipsis);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    assert_eq!(laid.leaves[0].lines, ["مرحبا..."]);
    assert!(laid.leaves[0].truncated);
}

#[test]
fn a_narrow_shaped_clip_row_uses_the_first_cluster_as_min_content() {
    let doc = Document::new(Node::Row(Container {
        style: Style {
            width: Some(Length::Chars(6)),
            ..Default::default()
        },
        children: vec![
            styled(
                "مرحبا بالعالم",
                Style {
                    overflow: Some(Overflow::Clip),
                    ..Default::default()
                },
            ),
            styled(
                "9",
                Style {
                    width: Some(Length::Chars(4)),
                    flex_shrink: Some(0),
                    ..Default::default()
                },
            ),
        ],
    }));
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    assert_eq!(laid.leaves[0].width, 24);
    assert_eq!(laid.leaves[0].lines, ["مر"]);
}

#[test]
fn a_narrow_shaped_ellipsis_row_uses_the_marker_as_min_content() {
    let doc = Document::new(Node::Row(Container {
        style: Style {
            width: Some(Length::Chars(6)),
            ..Default::default()
        },
        children: vec![
            styled(
                "مرحبا بالعالم",
                Style {
                    overflow: Some(Overflow::Ellipsis),
                    ..Default::default()
                },
            ),
            styled(
                "9",
                Style {
                    width: Some(Length::Chars(5)),
                    flex_shrink: Some(0),
                    ..Default::default()
                },
            ),
        ],
    }));
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    assert_eq!(laid.leaves[0].width, 30);
    assert_eq!(laid.leaves[0].lines, ["..."]);
}

#[test]
fn a_shaped_ellipsis_with_trailing_spaces_trims_without_panicking() {
    let doc = column_document(vec![styled(
        "مرحبا    ",
        Style {
            width: Some(Length::Dots(85)),
            overflow: Some(Overflow::Ellipsis),
            ..Default::default()
        },
    )]);
    let stub = StubMeasurer {
        line_height: 26,
        ..Default::default()
    };
    let laid = layout_with(&doc, &tm_t20iii(), &stub);
    assert_eq!(laid.leaves[0].lines, ["مرحبا..."]);
    assert!(laid.leaves[0].truncated);
}
