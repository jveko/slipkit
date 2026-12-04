//! Rules of the document format that serde's structure cannot express.

use alloc::format;
use alloc::string::{String, ToString};

use super::{Document, Node, Style};
use crate::Error;

const MAX_MAGNIFICATION: u8 = 8;
const MAX_QR_MODULE: u8 = 16;
const MAX_BARCODE_HEIGHT: u16 = 255;
const DRAWER_PINS: [u8; 2] = [2, 5];

pub(super) fn document(document: &Document) -> Result<(), Error> {
    node(&document.root, "root", Parent::Column)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Parent {
    Column,
    Row,
}

fn node(node: &Node, path: &str, parent: Parent) -> Result<(), Error> {
    match node {
        Node::Column(container) | Node::Row(container) => {
            style(&container.style, path)?;
            let this = if matches!(node, Node::Row(_)) {
                Parent::Row
            } else {
                Parent::Column
            };
            for (index, child) in container.children.iter().enumerate() {
                self::node(child, &format!("{path}.children[{index}]"), this)?;
            }
            Ok(())
        }
        Node::Text(text) => style(&text.style, path),
        Node::Divider(divider) => style(&divider.style, path),
        Node::Spacer(spacer) => style(&spacer.style, path),
        Node::Image(image) => {
            require(!image.data.is_empty(), path, "data", "must not be empty")?;
            require(image.width != Some(0), path, "width", "must be at least 1")?;
            style(&image.style, path)
        }
        Node::Qr(qr) => {
            require(!qr.data.is_empty(), path, "data", "must not be empty")?;
            if let Some(module) = qr.module {
                require(
                    (1..=MAX_QR_MODULE).contains(&module),
                    path,
                    "module",
                    &format!("must be 1–{MAX_QR_MODULE}, got {module}"),
                )?;
            }
            style(&qr.style, path)
        }
        Node::Barcode(barcode) => {
            require(!barcode.data.is_empty(), path, "data", "must not be empty")?;
            if let Some(height) = barcode.height {
                require(
                    (1..=MAX_BARCODE_HEIGHT).contains(&height),
                    path,
                    "height",
                    &format!("must be 1–{MAX_BARCODE_HEIGHT}, got {height}"),
                )?;
            }
            style(&barcode.style, path)
        }
        Node::Feed(_) | Node::Cut(_) => control(node, path, parent),
        Node::Drawer(drawer) => {
            if let Some(pin) = drawer.pin {
                require(
                    DRAWER_PINS.contains(&pin),
                    path,
                    "pin",
                    &format!("must be 2 or 5, got {pin}"),
                )?;
            }
            control(node, path, parent)
        }
    }
}

/// Paper and peripheral control acts on the whole line, so it cannot sit
/// beside other content in a row.
fn control(node: &Node, path: &str, parent: Parent) -> Result<(), Error> {
    if parent == Parent::Row {
        let kind = match node {
            Node::Feed(_) => "feed",
            Node::Cut(_) => "cut",
            _ => "drawer",
        };
        return Err(invalid(path, &format!("{kind} cannot be inside a row")));
    }
    Ok(())
}

fn style(style: &Style, path: &str) -> Result<(), Error> {
    if let Some([width, height]) = style.size {
        let range = 1..=MAX_MAGNIFICATION;
        require(
            range.contains(&width) && range.contains(&height),
            path,
            "style.size",
            &format!("each value must be 1–{MAX_MAGNIFICATION}, got [{width}, {height}]"),
        )?;
    }
    Ok(())
}

fn require(ok: bool, path: &str, field: &str, reason: &str) -> Result<(), Error> {
    if ok {
        Ok(())
    } else {
        Err(invalid(&format!("{path}.{field}"), reason))
    }
}

fn invalid(path: &str, reason: &str) -> Error {
    Error::Invalid {
        path: String::from(path),
        reason: reason.to_string(),
    }
}
