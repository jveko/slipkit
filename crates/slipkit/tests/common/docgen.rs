//! A small document tree for property tests.

use slipkit_core::Node;
use slipkit_core::model::{
    Barcode, BarcodeKind, Container, Cut, CutMode, Divider, Drawer, Ecc, Feed, Hri, Image, Qr,
    Spacer, Style, Text,
};

/// A 16x8 checker PNG.
pub const CHECKER_PNG_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAICAAAAADVHSBLAAAAE0lEQVR4nGP4z4AKGRjQReiiAgDweD/BNbbo/AAAAABJRU5ErkJggg==";

/// One node of the generated document tree.
#[derive(Debug, Clone)]
pub enum DocNode {
    /// A text leaf.
    Text { content: String, style: Style },
    /// A QR code leaf.
    Qr {
        data: String,
        module: u8,
        ecc: Ecc,
        style: Style,
    },
    /// A barcode leaf.
    Barcode {
        kind: BarcodeKind,
        data: String,
        height: u8,
        hri: Hri,
        style: Style,
    },
    /// A 16x8 checker image leaf.
    Image(Style),
    /// A full-width divider leaf.
    Divider { fill: char, style: Style },
    /// Flexible empty space.
    Spacer(Style),
    /// A vertical container.
    Column {
        style: Style,
        children: Vec<DocNode>,
    },
    /// A horizontal container.
    Row {
        style: Style,
        children: Vec<DocNode>,
    },
    /// A paper advance.
    Feed(u8),
    /// A paper cut.
    Cut(CutMode),
    /// A cash drawer pulse.
    Drawer(u8),
}

impl DocNode {
    /// Builds the document node this spec describes.
    pub fn node(&self) -> Node {
        match self {
            DocNode::Text { content, style } => Node::Text(Text {
                content: content.clone(),
                style: style.clone(),
            }),
            DocNode::Qr {
                data,
                module,
                ecc,
                style,
            } => Node::Qr(Qr {
                data: data.clone(),
                module: Some(*module),
                ecc: Some(*ecc),
                style: style.clone(),
            }),
            DocNode::Barcode {
                kind,
                data,
                height,
                hri,
                style,
            } => Node::Barcode(Barcode {
                kind: *kind,
                data: data.clone(),
                height: Some(u16::from(*height)),
                hri: Some(*hri),
                style: style.clone(),
            }),
            DocNode::Image(style) => Node::Image(Image {
                data: CHECKER_PNG_BASE64.into(),
                width: None,
                dither: None,
                style: style.clone(),
            }),
            DocNode::Divider { fill, style } => Node::Divider(Divider {
                fill: Some(*fill),
                style: style.clone(),
            }),
            DocNode::Spacer(style) => Node::Spacer(Spacer {
                style: style.clone(),
            }),
            DocNode::Column { style, children } => Node::Column(Container {
                style: style.clone(),
                children: children.iter().map(DocNode::node).collect(),
            }),
            DocNode::Row { style, children } => Node::Row(Container {
                style: style.clone(),
                children: children.iter().map(DocNode::node).collect(),
            }),
            DocNode::Feed(lines) => Node::Feed(Feed { lines: *lines }),
            DocNode::Cut(mode) => Node::Cut(Cut { mode: Some(*mode) }),
            DocNode::Drawer(pin) => Node::Drawer(Drawer { pin: Some(*pin) }),
        }
    }
}
