//! Rules of the document format that serde's structure cannot express.

use alloc::format;
use alloc::string::{String, ToString};

use super::{BarcodeKind, Document, Ecc, MAX_DEPTH, Node, Style};
use crate::Error;

const MAX_MAGNIFICATION: u8 = 8;
const MAX_QR_MODULE: u8 = 16;
const MAX_BARCODE_HEIGHT: u16 = 255;
const MAX_RAW_BYTES: usize = 65_536;
/// Base64 text that holds [`MAX_RAW_BYTES`] bytes: four characters per three
/// bytes, rounded up.
const MAX_RAW_BASE64: usize = MAX_RAW_BYTES.div_ceil(3) * 4;
const DRAWER_PINS: [u8; 2] = [2, 5];

pub(super) fn document(document: &Document) -> Result<(), Error> {
    node(&document.root, "root", false, 1)
}

/// `in_row` is true when any ancestor is a row, not only the direct parent.
/// `level` counts the root as level 1.
fn node(node: &Node, path: &str, in_row: bool, level: u16) -> Result<(), Error> {
    if level > MAX_DEPTH {
        return Err(invalid(
            path,
            &format!("nests deeper than {MAX_DEPTH} levels"),
        ));
    }
    match node {
        Node::Column(container) | Node::Row(container) => {
            style(&container.style, path)?;
            let in_row = in_row || matches!(node, Node::Row(_));
            for (index, child) in container.children.iter().enumerate() {
                self::node(
                    child,
                    &format!("{path}.children[{index}]"),
                    in_row,
                    level + 1,
                )?;
            }
            Ok(())
        }
        Node::Text(text) => {
            if let Some(c) = text.content.chars().find(|c| *c != '\n' && c.is_control()) {
                return Err(invalid(
                    &format!("{path}.content"),
                    &format!(
                        "must not contain control characters other than a line break (\\n), got {c:?}"
                    ),
                ));
            }
            style(&text.style, path)
        }
        Node::Divider(divider) => {
            if let Some(c) = divider.fill.filter(|c| c.is_control()) {
                return Err(invalid(
                    &format!("{path}.char"),
                    &format!("must not be a control character, got {c:?}"),
                ));
            }
            style(&divider.style, path)
        }
        Node::Spacer(spacer) => style(&spacer.style, path),
        Node::Image(image) => {
            require(!image.data.is_empty(), path, "data", "must not be empty")?;
            require(
                crate::image::decode(&image.data).is_some(),
                path,
                "data",
                "must be base64",
            )?;
            require(image.width != Some(0), path, "width", "must be at least 1")?;
            style(&image.style, path)
        }
        Node::Qr(qr) => {
            require(!qr.data.is_empty(), path, "data", "must not be empty")?;
            let ecc = qr.ecc.unwrap_or(Ecc::M);
            // Byte-mode capacity of a version 40 symbol, the largest any
            // printer can print.
            let capacity = usize::from(crate::qr::max_payload_bytes(ecc));
            require(
                qr.data.len() <= capacity,
                path,
                "data",
                &format!(
                    "is {} bytes. A QR code with error correction level {ecc:?} holds at most {capacity} bytes",
                    qr.data.len()
                ),
            )?;
            if let Some(module) = qr.module {
                require(
                    (1..=MAX_QR_MODULE).contains(&module),
                    path,
                    "module",
                    &format!("must be from 1 to {MAX_QR_MODULE}, got {module}"),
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
                    &format!("must be from 1 to {MAX_BARCODE_HEIGHT}, got {height}"),
                )?;
            }
            barcode_data(barcode.kind, &barcode.data, path)?;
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
        Node::Raw(raw) => {
            self::raw(raw, path)?;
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
            Node::Raw(_) => "raw",
            _ => "drawer",
        };
        return Err(invalid(path, &format!("{kind} cannot be inside a row")));
    }
    Ok(())
}

fn raw(raw: &super::Raw, path: &str) -> Result<(), Error> {
    if raw.escpos.is_none() && raw.starprnt.is_none() {
        return Err(invalid(path, "a raw node needs escpos or starprnt bytes"));
    }
    for (field, payload) in [("escpos", &raw.escpos), ("starprnt", &raw.starprnt)] {
        let Some(payload) = payload else { continue };
        let at = format!("{path}.{field}");
        // A text longer than the largest valid payload is rejected from its
        // length, before the decoder allocates the bytes.
        if payload.len() > MAX_RAW_BASE64 {
            return Err(invalid(&at, &oversize(base64_len(payload))));
        }
        let bytes = crate::image::decode(payload).ok_or_else(|| invalid(&at, "must be base64"))?;
        if bytes.is_empty() {
            return Err(invalid(&at, "must not be empty"));
        }
        if bytes.len() > MAX_RAW_BYTES {
            return Err(invalid(&at, &oversize(bytes.len())));
        }
    }
    Ok(())
}

/// Message for a payload above [`MAX_RAW_BYTES`].
fn oversize(bytes: usize) -> String {
    format!("is {bytes} bytes. A raw payload holds at most {MAX_RAW_BYTES} bytes")
}

/// Decoded length of a standard-base64 text, from its length and padding
/// alone.
fn base64_len(payload: &str) -> usize {
    let padding = payload
        .bytes()
        .rev()
        .take_while(|&byte| byte == b'=')
        .count()
        .min(2);
    payload.len() / 4 * 3 - padding
}

fn style(style: &Style, path: &str) -> Result<(), Error> {
    if let Some([width, height]) = style.size {
        let range = 1..=MAX_MAGNIFICATION;
        require(
            range.contains(&width) && range.contains(&height),
            path,
            "style.size",
            &format!("each value must be from 1 to {MAX_MAGNIFICATION}, got [{width}, {height}]"),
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

/// Longest payload the `GS k` length field can carry.
const MAX_BARCODE_PAYLOAD: usize = 255;

fn barcode_data(kind: BarcodeKind, data: &str, path: &str) -> Result<(), Error> {
    match kind {
        BarcodeKind::Upca => ean(data, "UPC-A", 11, 12, path),
        BarcodeKind::Ean13 => ean(data, "EAN-13", 12, 13, path),
        BarcodeKind::Ean8 => ean(data, "EAN-8", 7, 8, path),
        BarcodeKind::Code39 => code39(data, path),
        BarcodeKind::Itf => itf(data, path),
        BarcodeKind::Code128 => code128(data, path),
    }
}

fn ean(data: &str, name: &str, short: usize, full: usize, path: &str) -> Result<(), Error> {
    if let Some(character) = data.chars().find(|character| !character.is_ascii_digit()) {
        return require(
            false,
            path,
            "data",
            &format!("{name} takes digits only, got {character:?}"),
        );
    }
    let length = data.len();
    require(
        length == short || length == full,
        path,
        "data",
        &format!("{name} needs {short} or {full} digits, got {length}"),
    )?;
    if length == full {
        let expected = check_digit(&data.as_bytes()[..short]);
        let found = data.as_bytes()[short] - b'0';
        require(
            found == expected,
            path,
            "data",
            &format!("{name} check digit must be {expected}, got {found}"),
        )?;
    }
    Ok(())
}

fn code39(data: &str, path: &str) -> Result<(), Error> {
    if data.contains('*') {
        return require(false, path, "data", "Code 39 data must not contain '*'");
    }
    if let Some(character) = data.chars().find(|character| !is_code39(*character)) {
        return require(
            false,
            path,
            "data",
            &format!("Code 39 takes A-Z, 0-9, space and $ % + - . /, got {character:?}"),
        );
    }
    let length = data.len();
    require(
        length <= MAX_BARCODE_PAYLOAD,
        path,
        "data",
        &format!("Code 39 accepts 1 to {MAX_BARCODE_PAYLOAD} characters, got {length}"),
    )
}

fn is_code39(character: char) -> bool {
    character.is_ascii_uppercase()
        || character.is_ascii_digit()
        || matches!(character, ' ' | '$' | '%' | '+' | '-' | '.' | '/')
}

fn itf(data: &str, path: &str) -> Result<(), Error> {
    if let Some(character) = data.chars().find(|character| !character.is_ascii_digit()) {
        return require(
            false,
            path,
            "data",
            &format!("ITF takes digits only, got {character:?}"),
        );
    }
    let length = data.len();
    // One byte holds 255, but the count must be even, so at most 254.
    require(
        (2..=MAX_BARCODE_PAYLOAD - 1).contains(&length),
        path,
        "data",
        &format!(
            "ITF needs 2 to {} digits, got {length}",
            MAX_BARCODE_PAYLOAD - 1
        ),
    )?;
    require(
        length.is_multiple_of(2),
        path,
        "data",
        &format!("ITF needs an even number of digits, got {length}"),
    )
}

fn code128(data: &str, path: &str) -> Result<(), Error> {
    if let Some(character) = data
        .chars()
        .find(|character| !(' '..='~').contains(character))
    {
        return require(
            false,
            path,
            "data",
            &format!("Code 128 takes printable ASCII from 32 to 126, got {character:?}"),
        );
    }
    let length = escaped_len(data);
    require(
        length <= MAX_BARCODE_PAYLOAD,
        path,
        "data",
        &format!(
            "Code 128 payload is {length} bytes after escaping. The limit is {MAX_BARCODE_PAYLOAD} bytes"
        ),
    )
}

fn escaped_len(data: &str) -> usize {
    data.len() + 2 + data.bytes().filter(|byte| *byte == b'{').count()
}

fn check_digit(digits: &[u8]) -> u8 {
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| {
            let value = u32::from(*digit - b'0');
            if index.is_multiple_of(2) {
                3 * value
            } else {
                value
            }
        })
        .sum();
    ((10 - sum % 10) % 10) as u8
}
