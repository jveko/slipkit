//! Rules of the document format that serde's structure cannot express.

use alloc::format;
use alloc::string::{String, ToString};

use super::{Document, Ecc, Node, Style};
use crate::Error;

const MAX_MAGNIFICATION: u8 = 8;
const MAX_QR_MODULE: u8 = 16;
const MAX_BARCODE_HEIGHT: u16 = 255;
const DRAWER_PINS: [u8; 2] = [2, 5];

/// Bytes a version 40 QR code holds in byte mode (ISO/IEC 18004), the most
/// any printer can print.
fn qr_byte_capacity(ecc: Ecc) -> usize {
    match ecc {
        Ecc::L => 2953,
        Ecc::M => 2331,
        Ecc::Q => 1663,
        Ecc::H => 1273,
    }
}

pub(super) fn document(document: &Document) -> Result<(), Error> {
    node(&document.root, "root", false)
}

/// `in_row` is true when any ancestor is a row, not only the direct parent.
fn node(node: &Node, path: &str, in_row: bool) -> Result<(), Error> {
    match node {
        Node::Column(container) | Node::Row(container) => {
            style(&container.style, path)?;
            let in_row = in_row || matches!(node, Node::Row(_));
            for (index, child) in container.children.iter().enumerate() {
                self::node(child, &format!("{path}.children[{index}]"), in_row)?;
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
            let ecc = qr.ecc.unwrap_or(Ecc::M);
            let capacity = qr_byte_capacity(ecc);
            require(
                qr.data.len() <= capacity,
                path,
                "data",
                &format!(
                    "is {} bytes; a QR code at ecc {ecc:?} holds at most {capacity}",
                    qr.data.len()
                ),
            )?;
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
        Node::Feed(_) | Node::Cut(_) => control(node, path, in_row),
        Node::Drawer(drawer) => {
            if let Some(pin) = drawer.pin {
                require(
                    DRAWER_PINS.contains(&pin),
                    path,
                    "pin",
                    &format!("must be 2 or 5, got {pin}"),
                )?;
            }
            control(node, path, in_row)
        }
    }
}

/// Paper and peripheral control acts on the whole line, so it cannot sit
/// beside other content in a row, however deeply nested.
fn control(node: &Node, path: &str, in_row: bool) -> Result<(), Error> {
    if in_row {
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
