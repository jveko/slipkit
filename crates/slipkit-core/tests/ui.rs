//! The document builder.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use proptest::option;
use proptest::prelude::*;
use proptest::strategy::Union;
use slipkit_core::model::{
    AlignItems, BarcodeKind, Dither, Ecc, Font, Hri, Justify, Length, Overflow, TextAlign,
};
use slipkit_core::ui::*;
use slipkit_core::{Document, Error, Node};

#[test]
fn receipt_new_starts_with_a_column() {
    assert_eq!(
        Receipt::new().to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"column"}}"#
    );
    assert_eq!(Receipt::default(), Receipt::new());
}

#[test]
fn child_on_a_text_root_wraps_it() {
    let receipt = Receipt::root(text("first")).child(text("second"));
    assert_eq!(
        receipt.to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"column","children":[{"type":"text","content":"first"},{"type":"text","content":"second"}]}}"#
    );
}

#[test]
fn children_keep_order_and_from_json_round_trips() {
    let receipt = Receipt::new().children([text("one"), text("two")]);
    let json = receipt.to_json().unwrap();
    assert_eq!(
        json,
        r#"{"schema":1,"root":{"type":"column","children":[{"type":"text","content":"one"},{"type":"text","content":"two"}]}}"#
    );
    assert_eq!(
        Receipt::from(column().children([text("one"), text("two")]))
            .to_json()
            .unwrap(),
        json
    );
    assert_eq!(
        Receipt::root(row().children([text("one"), text("two")]))
            .to_json()
            .unwrap(),
        r#"{"schema":1,"root":{"type":"row","children":[{"type":"text","content":"one"},{"type":"text","content":"two"}]}}"#
    );
    let again = Receipt::from_json(&json).unwrap();
    assert_eq!(again.to_json().unwrap(), json);
    assert_eq!(
        again.to_json_pretty().unwrap(),
        serde_json::to_string_pretty(&again.document()).unwrap()
    );
}

#[test]
fn child_on_a_row_root_wraps_it() {
    let receipt = Receipt::root(row().children([text("a")])).child(text("b"));
    assert_eq!(
        receipt.to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"column","children":[{"type":"row","children":[{"type":"text","content":"a"}]},{"type":"text","content":"b"}]}}"#
    );
}

#[test]
fn receipt_conversions_round_trip() {
    let receipt = Receipt::new().child(text("x"));
    let document = receipt.into_document();
    let back = Receipt::from(document.clone());
    assert_eq!(back.as_ref(), &document);
    assert_eq!(Document::from(back), document);
}

#[test]
fn image_bytes_and_base64_agree() {
    let bytes = [1_u8, 2, 3];
    let from_bytes: Node = image_bytes(&bytes).into();
    let from_base64: Node = image_base64("AQID").into();
    assert_eq!(Document::new(from_bytes), Document::new(from_base64));
}

#[test]
fn invalid_base64_fails_validation_at_the_data_path() {
    let document = Document::new(image_base64("!!!!").into());
    match document.validate() {
        Err(Error::Invalid { path, .. }) => assert_eq!(path, "root.data"),
        other => panic!("expected an invalid data error, got {other:?}"),
    }
}

#[test]
fn raw_builder_serializes_base64_per_protocol() {
    let node: Node = raw().escpos(&[1, 2, 3]).starprnt(&[4, 5, 6]).into();
    assert_eq!(
        Document::new(node).to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"raw","escpos":"AQID","starprnt":"BAUG"}}"#
    );
}

#[test]
fn an_empty_raw_builder_fails_validation() {
    let document = Document::new(raw().into());
    match document.validate() {
        Err(Error::Invalid { path, .. }) => assert_eq!(path, "root"),
        other => panic!("expected an invalid raw error, got {other:?}"),
    }
}

#[test]
fn table_sets_each_column_width_in_order() {
    let table = table(
        [Length::Chars(6), Length::Chars(12)],
        [
            [text("a").into(), text("b").into()],
            [text("c").into(), text("d").into()],
        ],
    );
    assert_eq!(
        Receipt::from(table).to_json().unwrap(),
        r#"{"schema":1,"root":{"type":"column","children":[{"type":"row","children":[{"type":"text","content":"a","style":{"width":"6ch"}},{"type":"text","content":"b","style":{"width":"12ch"}}]},{"type":"row","children":[{"type":"text","content":"c","style":{"width":"6ch"}},{"type":"text","content":"d","style":{"width":"12ch"}}]}]}}"#
    );
}

#[test]
fn table_sets_the_width_of_every_content_node() {
    let widths = [
        Length::Dots(1),
        Length::Percent(50),
        Length::Chars(2),
        Length::Dots(3),
        Length::Chars(4),
        Length::Dots(5),
        Length::Chars(6),
        Length::Dots(7),
    ];
    let document = Receipt::from(table(
        widths,
        [[
            text("a").into(),
            divider().into(),
            spacer().into(),
            image_base64("AQID").into(),
            qr("x").into(),
            barcode(BarcodeKind::Code128, "ABC").into(),
            column().into(),
            row().into(),
        ]],
    ))
    .into_document();
    let Node::Column(root) = &document.root else {
        panic!("table root is a column");
    };
    let Node::Row(row) = &root.children[0] else {
        panic!("table row is a row");
    };
    for (cell, width) in row.children.iter().zip(widths) {
        let style = match cell {
            Node::Column(container) | Node::Row(container) => &container.style,
            Node::Text(text) => &text.style,
            Node::Divider(divider) => &divider.style,
            Node::Spacer(spacer) => &spacer.style,
            Node::Image(image) => &image.style,
            Node::Qr(qr) => &qr.style,
            Node::Barcode(barcode) => &barcode.style,
            other => panic!("unexpected control cell {other:?}"),
        };
        assert_eq!(style.width, Some(width));
    }
}

#[test]
fn length_from_u16_is_dots() {
    assert_eq!(Length::from(384_u16), Length::Dots(384));
    assert_ne!(Length::from(384_u16), Length::Chars(384));
}

#[test]
fn an_out_of_range_size_fails_validation_at_the_style_path() {
    let document = Document::new(text("x").size(0, 9).into());
    match document.validate() {
        Err(Error::Invalid { path, .. }) => assert_eq!(path, "root.style.size"),
        other => panic!("expected an invalid size error, got {other:?}"),
    }
}

#[test]
fn node_ranges_fail_validation_at_their_paths() {
    let cases = [
        (Document::new(qr("x").module(0).into()), "root.module"),
        (
            Document::new(barcode(BarcodeKind::Code128, "ABC").height(0).into()),
            "root.height",
        ),
        (Document::new(drawer().pin(3).into()), "root.pin"),
    ];
    for (document, path) in cases {
        match document.validate() {
            Err(Error::Invalid { path: actual, .. }) => assert_eq!(actual, path),
            other => panic!("expected an invalid value at {path}, got {other:?}"),
        }
    }
}

#[test]
fn optional_node_fields_start_unset() {
    use slipkit_core::model::{Barcode, Cut, Drawer, Image, Qr, Style};
    assert_eq!(
        Document::new(qr("x").into()),
        Document::new(Node::Qr(Qr {
            data: String::from("x"),
            module: None,
            ecc: None,
            style: Style::default(),
        }))
    );
    assert_eq!(
        Document::new(barcode(BarcodeKind::Code128, "ABC").into()),
        Document::new(Node::Barcode(Barcode {
            kind: BarcodeKind::Code128,
            data: String::from("ABC"),
            height: None,
            hri: None,
            style: Style::default(),
        }))
    );
    assert_eq!(
        Document::new(drawer().into()),
        Document::new(Node::Drawer(Drawer { pin: None }))
    );
    assert_eq!(
        Document::new(image_base64("AQID").into()),
        Document::new(Node::Image(Image {
            data: String::from("AQID"),
            width: None,
            dither: None,
            style: Style::default(),
        }))
    );
    assert_eq!(
        Document::new(cut().into()),
        Document::new(Node::Cut(Cut { mode: None }))
    );
}

#[test]
fn a_control_cell_in_a_table_fails_validation_inside_the_row() {
    let feed = slipkit_core::model::Node::Feed(slipkit_core::model::Feed { lines: 1 });
    let table: Node = table(
        [Length::Chars(6), Length::Chars(6)],
        [[feed, text("x").into()]],
    )
    .into();
    let document = Document::new(table);
    match document.validate() {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.children[0].children[0]");
            assert!(reason.contains("cannot be inside a row"));
        }
        other => panic!("expected an invalid control error, got {other:?}"),
    }
}

#[derive(Debug, Clone)]
enum Spec {
    Text {
        content: String,
        style: StyleSpec,
    },
    Divider {
        fill: Option<char>,
        style: StyleSpec,
    },
    Spacer(StyleSpec),
    Image {
        bytes: Vec<u8>,
        target_width: Option<u16>,
        dither: Option<Dither>,
        style: StyleSpec,
    },
    Qr {
        data: String,
        module: Option<u8>,
        ecc: Option<Ecc>,
        style: StyleSpec,
    },
    Barcode {
        kind: BarcodeKind,
        data: String,
        height: Option<u16>,
        hri: Option<Hri>,
        style: StyleSpec,
    },
    Column {
        style: StyleSpec,
        children: Vec<Spec>,
    },
    Row {
        style: StyleSpec,
        children: Vec<Spec>,
    },
    Feed(u8),
    Cut(Option<slipkit_core::model::CutMode>),
    Drawer(Option<u8>),
    Raw {
        escpos: Option<Vec<u8>>,
        starprnt: Option<Vec<u8>>,
    },
}

#[derive(Debug, Clone, Default)]
struct StyleSpec {
    justify: Option<Justify>,
    align_items: Option<AlignItems>,
    gap: Option<Length>,
    padding: Option<Length>,
    width: Option<Length>,
    flex_grow: Option<u16>,
    flex_shrink: Option<u16>,
    align_self: Option<AlignItems>,
    size: Option<[u8; 2]>,
    bold: Option<bool>,
    underline: Option<bool>,
    invert: Option<bool>,
    font: Option<Font>,
    align: Option<TextAlign>,
    wrap: Option<bool>,
    overflow: Option<Overflow>,
}

/// Builds the payload structs directly, the way a caller writes JSON by hand.
fn expected_node(spec: &Spec) -> Node {
    use slipkit_core::model::{
        Barcode, Container, Cut, Divider, Drawer, Feed, Image, Qr, Raw, Spacer, Text,
    };
    match spec {
        Spec::Text { content, style } => Node::Text(Text {
            content: content.clone(),
            style: expected_style(style),
        }),
        Spec::Divider { fill, style } => Node::Divider(Divider {
            fill: *fill,
            style: expected_style(style),
        }),
        Spec::Spacer(style) => Node::Spacer(Spacer {
            style: expected_style(style),
        }),
        Spec::Image {
            bytes,
            target_width,
            dither,
            style,
        } => Node::Image(Image {
            data: STANDARD.encode(bytes),
            width: *target_width,
            dither: *dither,
            style: expected_style(style),
        }),
        Spec::Qr {
            data,
            module,
            ecc,
            style,
        } => Node::Qr(Qr {
            data: data.clone(),
            module: *module,
            ecc: *ecc,
            style: expected_style(style),
        }),
        Spec::Barcode {
            kind,
            data,
            height,
            hri,
            style,
        } => Node::Barcode(Barcode {
            kind: *kind,
            data: data.clone(),
            height: *height,
            hri: *hri,
            style: expected_style(style),
        }),
        Spec::Column { style, children } => Node::Column(Container {
            style: expected_style(style),
            children: children.iter().map(expected_node).collect(),
        }),
        Spec::Row { style, children } => Node::Row(Container {
            style: expected_style(style),
            children: children.iter().map(expected_node).collect(),
        }),
        Spec::Feed(lines) => Node::Feed(Feed { lines: *lines }),
        Spec::Cut(mode) => Node::Cut(Cut { mode: *mode }),
        Spec::Drawer(pin) => Node::Drawer(Drawer { pin: *pin }),
        Spec::Raw { escpos, starprnt } => {
            let mut raw = Raw::default();
            raw.escpos = escpos.as_ref().map(|bytes| STANDARD.encode(bytes));
            raw.starprnt = starprnt.as_ref().map(|bytes| STANDARD.encode(bytes));
            Node::Raw(raw)
        }
    }
}

fn expected_style(spec: &StyleSpec) -> slipkit_core::model::Style {
    slipkit_core::model::Style {
        justify: spec.justify,
        align_items: spec.align_items,
        gap: spec.gap,
        padding: spec.padding,
        width: spec.width,
        flex_grow: spec.flex_grow,
        flex_shrink: spec.flex_shrink,
        align_self: spec.align_self,
        size: spec.size,
        bold: spec.bold,
        underline: spec.underline,
        invert: spec.invert,
        font: spec.font,
        align: spec.align,
        wrap: spec.wrap,
        overflow: spec.overflow,
    }
}

/// Applies every set `Style` field of a leaf builder.
macro_rules! set_style {
    ($builder:expr, $style:expr) => {{
        #[allow(unused_mut)]
        let mut builder = $builder;
        let style = $style;
        if let Some(value) = style.width {
            builder = builder.width(value);
        }
        if let Some(value) = style.flex_grow {
            builder = builder.flex_grow(value);
        }
        if let Some(value) = style.flex_shrink {
            builder = builder.flex_shrink(value);
        }
        if let Some(value) = style.align_self {
            builder = builder.align_self(value);
        }
        if let Some([width, height]) = style.size {
            builder = builder.size(width, height);
        }
        if let Some(value) = style.bold {
            builder = if value {
                builder.bold()
            } else {
                builder.no_bold()
            };
        }
        if let Some(value) = style.underline {
            builder = if value {
                builder.underline()
            } else {
                builder.no_underline()
            };
        }
        if let Some(value) = style.invert {
            builder = if value {
                builder.invert()
            } else {
                builder.no_invert()
            };
        }
        if let Some(value) = style.font {
            builder = builder.font(value);
        }
        if let Some(value) = style.align {
            builder = builder.align(value);
        }
        if let Some(value) = style.wrap {
            builder = if value {
                builder.wrap()
            } else {
                builder.no_wrap()
            };
        }
        if let Some(value) = style.overflow {
            builder = builder.overflow(value);
        }
        builder
    }};
}

/// Applies the container-only fields on top of the shared style fields.
macro_rules! set_container_style {
    ($builder:expr, $style:expr) => {{
        let mut builder = set_style!($builder, $style);
        let style = $style;
        if let Some(value) = style.justify {
            builder = builder.justify(value);
        }
        if let Some(value) = style.align_items {
            builder = builder.align_items(value);
        }
        if let Some(value) = style.gap {
            builder = builder.gap(value);
        }
        if let Some(value) = style.padding {
            builder = builder.padding(value);
        }
        builder
    }};
}

/// Builds the same node through the builder API.
fn builder_node(spec: &Spec) -> Node {
    match spec {
        Spec::Text { content, style } => set_style!(text(content.clone()), style).into(),
        Spec::Divider { fill, style } => {
            let builder = divider();
            let builder = match fill {
                Some(fill) => builder.fill(*fill),
                None => builder,
            };
            set_style!(builder, style).into()
        }
        Spec::Spacer(style) => set_style!(spacer(), style).into(),
        Spec::Image {
            bytes,
            target_width,
            dither,
            style,
        } => {
            let builder = image_bytes(bytes);
            let builder = match target_width {
                Some(width) => builder.target_width(*width),
                None => builder,
            };
            let builder = match dither {
                Some(dither) => builder.dither(*dither),
                None => builder,
            };
            set_style!(builder, style).into()
        }
        Spec::Qr {
            data,
            module,
            ecc,
            style,
        } => {
            let builder = qr(data.clone());
            let builder = match module {
                Some(module) => builder.module(*module),
                None => builder,
            };
            let builder = match ecc {
                Some(ecc) => builder.ecc(*ecc),
                None => builder,
            };
            set_style!(builder, style).into()
        }
        Spec::Barcode {
            kind,
            data,
            height,
            hri,
            style,
        } => {
            let builder = barcode(*kind, data.clone());
            let builder = match height {
                Some(height) => builder.height(*height),
                None => builder,
            };
            let builder = match hri {
                Some(hri) => builder.hri(*hri),
                None => builder,
            };
            set_style!(builder, style).into()
        }
        Spec::Column { style, children } => {
            let mut builder = column();
            for child in children {
                builder = builder.child(builder_node(child));
            }
            set_container_style!(builder, style).into()
        }
        Spec::Row { style, children } => {
            let mut builder = row();
            for child in children {
                builder = builder.child(builder_node(child));
            }
            set_container_style!(builder, style).into()
        }
        Spec::Feed(lines) => feed(*lines).into(),
        Spec::Cut(mode) => {
            let builder = cut();
            let builder = match mode {
                Some(mode) => builder.mode(*mode),
                None => builder,
            };
            builder.into()
        }
        Spec::Drawer(pin) => {
            let builder = drawer();
            let builder = match pin {
                Some(pin) => builder.pin(*pin),
                None => builder,
            };
            builder.into()
        }
        Spec::Raw { escpos, starprnt } => {
            let builder = raw();
            let builder = match escpos {
                Some(bytes) => builder.escpos(bytes),
                None => builder,
            };
            let builder = match starprnt {
                Some(bytes) => builder.starprnt(bytes),
                None => builder,
            };
            builder.into()
        }
    }
}

fn length_strategy() -> impl Strategy<Value = Length> {
    prop_oneof![
        any::<u16>().prop_map(Length::Dots),
        (0u8..=100).prop_map(Length::Percent),
        any::<u16>().prop_map(Length::Chars),
    ]
}

fn align_items_strategy() -> impl Strategy<Value = AlignItems> {
    prop_oneof![
        Just(AlignItems::Start),
        Just(AlignItems::End),
        Just(AlignItems::Center),
        Just(AlignItems::Stretch),
    ]
}

fn justify_strategy() -> impl Strategy<Value = Justify> {
    prop_oneof![
        Just(Justify::Start),
        Just(Justify::End),
        Just(Justify::Center),
        Just(Justify::SpaceBetween),
        Just(Justify::SpaceAround),
        Just(Justify::SpaceEvenly),
    ]
}

fn font_strategy() -> impl Strategy<Value = Font> {
    prop_oneof![Just(Font::A), Just(Font::B)]
}

fn text_align_strategy() -> impl Strategy<Value = TextAlign> {
    prop_oneof![
        Just(TextAlign::Left),
        Just(TextAlign::Center),
        Just(TextAlign::Right),
    ]
}

fn overflow_strategy() -> impl Strategy<Value = Overflow> {
    prop_oneof![
        Just(Overflow::Wrap),
        Just(Overflow::Clip),
        Just(Overflow::Ellipsis),
    ]
}

fn dither_strategy() -> impl Strategy<Value = Dither> {
    prop_oneof![
        Just(Dither::FloydSteinberg),
        Just(Dither::Atkinson),
        Just(Dither::Threshold),
    ]
}

fn ecc_strategy() -> impl Strategy<Value = Ecc> {
    prop_oneof![Just(Ecc::L), Just(Ecc::M), Just(Ecc::Q), Just(Ecc::H),]
}

fn hri_strategy() -> impl Strategy<Value = Hri> {
    prop_oneof![
        Just(Hri::None),
        Just(Hri::Above),
        Just(Hri::Below),
        Just(Hri::Both),
    ]
}

fn cut_mode_strategy() -> impl Strategy<Value = slipkit_core::model::CutMode> {
    prop_oneof![
        Just(slipkit_core::model::CutMode::Full),
        Just(slipkit_core::model::CutMode::Partial),
    ]
}

fn style_spec_strategy() -> impl Strategy<Value = StyleSpec> {
    let layout = (
        option::of(justify_strategy()),
        option::of(align_items_strategy()),
        option::of(length_strategy()),
        option::of(length_strategy()),
        option::of(length_strategy()),
        option::of(any::<u16>()),
        option::of(any::<u16>()),
        option::of(align_items_strategy()),
    );
    let text = (
        option::of((1u8..=8, 1u8..=8).prop_map(|(width, height)| [width, height])),
        option::of(any::<bool>()),
        option::of(any::<bool>()),
        option::of(any::<bool>()),
        option::of(font_strategy()),
        option::of(text_align_strategy()),
        option::of(any::<bool>()),
        option::of(overflow_strategy()),
    );
    (layout, text).prop_map(|(layout, text)| StyleSpec {
        justify: layout.0,
        align_items: layout.1,
        gap: layout.2,
        padding: layout.3,
        width: layout.4,
        flex_grow: layout.5,
        flex_shrink: layout.6,
        align_self: layout.7,
        size: text.0,
        bold: text.1,
        underline: text.2,
        invert: text.3,
        font: text.4,
        align: text.5,
        wrap: text.6,
        overflow: text.7,
    })
}

/// A style with the container-only fields always unset, for leaf nodes.
fn leaf_style_strategy() -> impl Strategy<Value = StyleSpec> {
    style_spec_strategy().prop_map(|style| StyleSpec {
        justify: None,
        align_items: None,
        gap: None,
        padding: None,
        ..style
    })
}

fn container_style_strategy() -> impl Strategy<Value = StyleSpec> {
    style_spec_strategy()
}

fn text_strategy() -> impl Strategy<Value = Spec> {
    (
        proptest::string::string_regex("[ -~]{0,40}").unwrap(),
        leaf_style_strategy(),
    )
        .prop_map(|(content, style)| Spec::Text { content, style })
}

fn divider_strategy() -> impl Strategy<Value = Spec> {
    (
        option::of(proptest::char::range(' ', '~')),
        leaf_style_strategy(),
    )
        .prop_map(|(fill, style)| Spec::Divider { fill, style })
}

fn spacer_strategy() -> impl Strategy<Value = Spec> {
    leaf_style_strategy().prop_map(Spec::Spacer)
}

fn image_strategy() -> impl Strategy<Value = Spec> {
    (
        prop::collection::vec(any::<u8>(), 1..=64),
        option::of(1u16..=u16::MAX),
        option::of(dither_strategy()),
        leaf_style_strategy(),
    )
        .prop_map(|(bytes, target_width, dither, style)| Spec::Image {
            bytes,
            target_width,
            dither,
            style,
        })
}

fn qr_strategy() -> impl Strategy<Value = Spec> {
    (
        proptest::string::string_regex("[ -~]{1,1000}").unwrap(),
        option::of(1u8..=16),
        option::of(ecc_strategy()),
        leaf_style_strategy(),
    )
        .prop_map(|(data, module, ecc, style)| Spec::Qr {
            data,
            module,
            ecc,
            style,
        })
}

fn barcode_parts_strategy() -> impl Strategy<Value = (BarcodeKind, String)> {
    let digits = |length: usize| {
        prop::collection::vec(b'0'..=b'9', length).prop_map(|digits| {
            digits
                .iter()
                .map(|digit| char::from(*digit))
                .collect::<String>()
        })
    };
    let itf = proptest::string::string_regex("[0-9]{2,100}")
        .unwrap()
        .prop_map(|data| {
            if data.len() % 2 == 0 {
                data
            } else {
                data[..data.len() - 1].to_string()
            }
        });
    prop_oneof![
        proptest::string::string_regex("[ -~]{1,100}")
            .unwrap()
            .prop_map(|data| (BarcodeKind::Code128, data)),
        digits(12).prop_map(|data| (BarcodeKind::Ean13, data)),
        digits(7).prop_map(|data| (BarcodeKind::Ean8, data)),
        digits(11).prop_map(|data| (BarcodeKind::Upca, data)),
        proptest::string::string_regex("[0-9A-Z $%+./-]{1,100}")
            .unwrap()
            .prop_map(|data| (BarcodeKind::Code39, data)),
        itf.prop_map(|data| (BarcodeKind::Itf, data)),
    ]
}

fn barcode_strategy() -> impl Strategy<Value = Spec> {
    (
        barcode_parts_strategy(),
        option::of(1u16..=255),
        option::of(hri_strategy()),
        leaf_style_strategy(),
    )
        .prop_map(|((kind, data), height, hri, style)| Spec::Barcode {
            kind,
            data,
            height,
            hri,
            style,
        })
}

fn feed_strategy() -> impl Strategy<Value = Spec> {
    any::<u8>().prop_map(Spec::Feed)
}

fn cut_strategy() -> impl Strategy<Value = Spec> {
    option::of(cut_mode_strategy()).prop_map(Spec::Cut)
}

fn drawer_strategy() -> impl Strategy<Value = Spec> {
    option::of(prop_oneof![Just(2u8), Just(5u8)]).prop_map(Spec::Drawer)
}

fn raw_strategy() -> impl Strategy<Value = Spec> {
    let payload = || prop::collection::vec(any::<u8>(), 1..=16);
    prop_oneof![
        (payload(), option::of(payload())).prop_map(|(escpos, starprnt)| Spec::Raw {
            escpos: Some(escpos),
            starprnt,
        }),
        (option::of(payload()), payload()).prop_map(|(escpos, starprnt)| Spec::Raw {
            escpos,
            starprnt: Some(starprnt)
        }),
    ]
}

fn leaf_strategy() -> BoxedStrategy<Spec> {
    Union::new(vec![
        text_strategy().boxed(),
        divider_strategy().boxed(),
        spacer_strategy().boxed(),
        image_strategy().boxed(),
        qr_strategy().boxed(),
        barcode_strategy().boxed(),
        feed_strategy().boxed(),
        cut_strategy().boxed(),
        drawer_strategy().boxed(),
        raw_strategy().boxed(),
    ])
    .boxed()
}

/// Removes every control node below a row, at any depth, because validation
/// rejects feed, cut, drawer and raw nodes anywhere inside a row.
fn row_children(children: Vec<Spec>) -> Vec<Spec> {
    children
        .into_iter()
        .filter_map(|child| match child {
            Spec::Feed(_) | Spec::Cut(_) | Spec::Drawer(_) | Spec::Raw { .. } => None,
            Spec::Column { style, children } => Some(Spec::Column {
                style,
                children: row_children(children),
            }),
            Spec::Row { style, children } => Some(Spec::Row {
                style,
                children: row_children(children),
            }),
            leaf => Some(leaf),
        })
        .collect()
}

fn spec_strategy() -> BoxedStrategy<Spec> {
    leaf_strategy()
        .prop_recursive(2, 16, 4, |inner| {
            prop_oneof![
                (
                    container_style_strategy(),
                    prop::collection::vec(inner.clone(), 0..=3),
                )
                    .prop_map(|(style, children)| Spec::Column { style, children })
                    .boxed(),
                (
                    container_style_strategy(),
                    prop::collection::vec(inner, 0..=3),
                )
                    .prop_map(|(style, children)| Spec::Row {
                        style,
                        children: row_children(children),
                    })
                    .boxed(),
            ]
            .boxed()
        })
        .boxed()
}

proptest! {
    #[test]
    fn builder_and_model_agree(spec in spec_strategy()) {
        let expected = Document::new(expected_node(&spec));
        let built = Document::new(builder_node(&spec));
        prop_assert_eq!(&built, &expected);
        let json = built.to_json().unwrap();
        prop_assert_eq!(&Document::from_json(&json).unwrap(), &expected);
        prop_assert_eq!(Document::from_json(&json).unwrap().to_json().unwrap(), json);
    }
}
