//! Sizes the print grid and maps document styles to taffy styles.
//!
//! Taffy consumes these styles during layout. It never appears in slipkit's
//! public API.

use taffy::style::{
    AlignItems as TaffyAlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage,
    LengthPercentageAuto, Style as TaffyStyle,
};
use taffy::{Rect as TaffyRect, Size as TaffySize};

use super::{Parent, Pass, Quiet, TextStyle};
use crate::Profile;
use crate::model::{
    AlignItems, Barcode, BarcodeKind, Ecc, Font, Hri, Justify, Length, Node, Overflow, Style,
};

/// Returns the native grid width for a profile, in dots.
///
/// Font A's column count times its cell width, capped at the paper width when
/// the profile reports one. Without a column count for font A (or with zero),
/// the paper width divided by the cell width, rounded down, sets the column
/// count, or 384 dots divided by the cell width when the paper width is unknown.
pub(super) fn grid_width(profile: &Profile) -> u16 {
    let cell = profile.cell(Font::A).width.max(1);
    let width_dots = profile.media.width_dots;
    let columns = match profile.columns(0) {
        Some(columns) if columns > 0 => columns,
        _ => match width_dots {
            Some(width) => width / cell,
            None => 384 / cell,
        },
    };
    let grid = (u32::from(columns) * u32::from(cell)).min(u32::from(u16::MAX)) as u16;
    match width_dots {
        Some(width) => grid.min(width),
        None => grid,
    }
}

/// Returns the style carried by a node, or `None` for a control node.
pub(super) fn node_style(node: &Node) -> Option<&Style> {
    match node {
        Node::Column(container) | Node::Row(container) => Some(&container.style),
        Node::Text(text) => Some(&text.style),
        Node::Divider(divider) => Some(&divider.style),
        Node::Spacer(spacer) => Some(&spacer.style),
        Node::Image(image) => Some(&image.style),
        Node::Qr(qr) => Some(&qr.style),
        Node::Barcode(barcode) => Some(&barcode.style),
        Node::Feed(_) | Node::Cut(_) | Node::Drawer(_) | Node::Raw(_) => None,
    }
}

/// Resolves the inherited text style for a node.
pub(super) fn resolve_style(parent: &TextStyle, style: &Style) -> TextStyle {
    let size = style.size.unwrap_or(parent.size);
    let overflow = style.overflow.or(parent.overflow);
    let wrap = match overflow {
        Some(Overflow::Wrap) => true,
        Some(Overflow::Clip | Overflow::Ellipsis) => false,
        None => style.wrap.unwrap_or(parent.wrap),
    };
    TextStyle {
        bold: style.bold.unwrap_or(parent.bold),
        underline: style.underline.unwrap_or(parent.underline),
        invert: style.invert.unwrap_or(parent.invert),
        size: [size[0].clamp(1, 8), size[1].clamp(1, 8)],
        font: style.font.unwrap_or(parent.font),
        align: style.align.unwrap_or(parent.align),
        wrap,
        overflow,
    }
}

/// Maps a document node onto a taffy style.
///
/// `intrinsic` is the probed image size; it matters only for images. The
/// returned flag is set when the node reserves clear space on a side.
pub(super) fn taffy_style(
    node: &Node,
    style: TextStyle,
    pass: &Pass<'_, '_>,
    parent: Parent,
    intrinsic: Option<(u32, u32)>,
) -> (TaffyStyle, bool) {
    let profile = pass.profile;
    let grid = pass.grid;
    let parent_is_row = parent.is_row;
    let parent_align = parent.align;
    let mut horizontal_quiet = false;
    let mut mapped = TaffyStyle::default();
    if let Some(raw) = node_style(node) {
        if let Some(width) = raw.width {
            mapped.size.width = dimension(width, &style, profile);
        }
        if let Some(grow) = raw.flex_grow {
            mapped.flex_grow = f32::from(grow);
        }
        if let Some(shrink) = raw.flex_shrink {
            mapped.flex_shrink = f32::from(shrink);
        }
        if let Some(align_self) = raw.align_self {
            mapped.align_self = Some(taffy_align(align_self));
        }
    }

    if let Node::Column(container) | Node::Row(container) = node {
        mapped.flex_direction = if matches!(node, Node::Row(_)) {
            FlexDirection::Row
        } else {
            FlexDirection::Column
        };
        let raw = &container.style;
        if let Some(justify) = raw.justify {
            mapped.justify_content = taffy_justify(justify);
        }
        if let Some(align_items) = raw.align_items {
            mapped.align_items = taffy_align(align_items);
        }
        if let Some(gap) = raw.gap {
            let gap = length_percentage(gap, &style, profile);
            mapped.gap = TaffySize {
                width: gap,
                height: gap,
            };
        }
        if let Some(padding) = raw.padding {
            let padding = length_percentage(padding, &style, profile);
            mapped.padding = TaffyRect {
                left: padding,
                right: padding,
                top: padding,
                bottom: padding,
            };
        }
    }

    if let Node::Divider(divider) = node {
        let advance = profile.line_advance(style.font, style.size[1]);
        mapped.size.height = Dimension::length(f32::from(advance));
        if divider.style.width.is_none() {
            if divider.style.align_self.is_none() && !parent_is_row {
                mapped.align_self = Some(TaffyAlignItems::STRETCH);
            }
            if parent_is_row && divider.style.flex_grow.is_none() {
                mapped.flex_grow = 1.0;
            }
        } else if divider.style.flex_shrink.is_none() {
            mapped.flex_shrink = 0.0;
        }
    }

    if let Node::Spacer(spacer) = node
        && spacer.style.width.is_none()
    {
        mapped.size.width = Dimension::length(0.0);
        if spacer.style.flex_grow.is_none() {
            mapped.flex_grow = 1.0;
        }
    }

    if let Node::Image(image) = node {
        mapped.size.width = match image.style.width {
            Some(width) => dimension(width, &style, profile),
            None => {
                let width = image
                    .width
                    .or_else(|| {
                        intrinsic.map(|(width, _)| u16::try_from(width).unwrap_or(u16::MAX))
                    })
                    .unwrap_or(grid)
                    .min(grid);
                Dimension::length(f32::from(width))
            }
        };
        mapped.max_size.width = LengthPercentageAuto::length(f32::from(grid));
        mapped.size.height = if intrinsic.is_some() {
            Dimension::auto()
        } else {
            Dimension::length(0.0)
        };
        let effective = image.style.align_self.unwrap_or(parent_align);
        if effective == AlignItems::Stretch {
            mapped.align_self = Some(TaffyAlignItems::START);
        }
        mapped.flex_grow = 0.0;
        mapped.flex_shrink = 0.0;
    }

    if let Node::Qr(qr) = node {
        let module = qr.module.unwrap_or(6);
        let size = qr_size(&qr.data, qr.ecc.unwrap_or(Ecc::M), module);
        mapped.size.width = Dimension::length(f32::from(size));
        mapped.size.height = Dimension::length(f32::from(size));
        mapped.flex_shrink = qr.style.flex_shrink.map(f32::from).unwrap_or(0.0);
        let clear = u16::from(module).saturating_mul(4);
        let length = LengthPercentageAuto::length(f32::from(clear));
        mapped.margin.top = length;
        mapped.margin.bottom = length;
        if pass.quiet == Quiet::Full && parent.in_row {
            if parent.faces_left {
                mapped.margin.left = length;
                horizontal_quiet = true;
            }
            if parent.faces_right {
                mapped.margin.right = length;
                horizontal_quiet = true;
            }
        }
    }

    if let Node::Barcode(barcode) = node {
        let module = super::planned_module(node, pass.module_plan);
        mapped.size.width = match barcode.style.width {
            Some(width) => dimension(width, &style, profile),
            None => Dimension::length(f32::from(crate::barcode::barcode_width(
                barcode.kind,
                &barcode.data,
                module,
                profile,
            ))),
        };
        mapped.size.height = Dimension::length(f32::from(barcode_height(barcode, profile)));
        mapped.flex_shrink = barcode.style.flex_shrink.map(f32::from).unwrap_or(0.0);
        if pass.quiet == Quiet::Full && parent.in_row {
            let (left, right) = quiet_modules(barcode.kind);
            if parent.faces_left {
                mapped.margin.left =
                    LengthPercentageAuto::length(f32::from(left) * f32::from(module));
                horizontal_quiet = true;
            }
            if parent.faces_right {
                mapped.margin.right =
                    LengthPercentageAuto::length(f32::from(right) * f32::from(module));
                horizontal_quiet = true;
            }
        }
    }

    (mapped, horizontal_quiet)
}

/// Returns the left and right clear space of a linear code, in modules.
fn quiet_modules(kind: BarcodeKind) -> (u8, u8) {
    match kind {
        BarcodeKind::Ean13 => (11, 7),
        BarcodeKind::Ean8 => (7, 7),
        BarcodeKind::Upca => (9, 9),
        BarcodeKind::Code128 | BarcodeKind::Code39 | BarcodeKind::Itf => (10, 10),
    }
}

/// Returns the side length of a square QR symbol in dots.
pub(crate) fn qr_size(data: &str, ecc: Ecc, module: u8) -> u16 {
    let modules = crate::qr::modules_per_side(ecc, data.len());
    u32::from(module)
        .saturating_mul(u32::from(modules))
        .min(u32::from(u16::MAX)) as u16
}

/// Returns the bar height plus the space reserved for the human-readable
/// lines.
fn barcode_height(barcode: &Barcode, profile: &Profile) -> u16 {
    let lines = match barcode.hri.unwrap_or(Hri::Below) {
        Hri::None => 0,
        Hri::Above | Hri::Below => 1,
        Hri::Both => 2,
    };
    let bars = u32::from(barcode.height.unwrap_or(80));
    let hri = u32::from(profile.cell(Font::A).height) * lines;
    bars.saturating_add(hri).min(u32::from(u16::MAX)) as u16
}

/// Converts a width length to a taffy dimension.
fn dimension(length: Length, style: &TextStyle, profile: &Profile) -> Dimension {
    match length {
        Length::Dots(dots) => Dimension::length(f32::from(dots)),
        Length::Percent(percent) => Dimension::percent(f32::from(percent.min(100)) / 100.0),
        Length::Chars(chars) => Dimension::length(f32::from(chars_dots(chars, style, profile))),
    }
}

/// Converts a gap or padding length to a taffy length percentage.
fn length_percentage(length: Length, style: &TextStyle, profile: &Profile) -> LengthPercentage {
    match length {
        Length::Dots(dots) => LengthPercentage::length(f32::from(dots)),
        Length::Percent(percent) => LengthPercentage::percent(f32::from(percent.min(100)) / 100.0),
        Length::Chars(chars) => {
            LengthPercentage::length(f32::from(chars_dots(chars, style, profile)))
        }
    }
}

/// Converts a character-cell length to dots at the node's resolved font and
/// size.
fn chars_dots(chars: u16, style: &TextStyle, profile: &Profile) -> u16 {
    let cell = u64::from(profile.cell(style.font).width);
    let dots = u64::from(chars) * cell * u64::from(style.size[0]);
    dots.min(u64::from(u16::MAX)) as u16
}

/// Converts a document alignment keyword to its taffy equivalent.
fn taffy_align(align: AlignItems) -> TaffyAlignItems {
    match align {
        AlignItems::Start => TaffyAlignItems::START,
        AlignItems::End => TaffyAlignItems::END,
        AlignItems::Center => TaffyAlignItems::CENTER,
        AlignItems::Stretch => TaffyAlignItems::STRETCH,
    }
}

/// Converts a document justification keyword to its taffy equivalent.
fn taffy_justify(justify: Justify) -> JustifyContent {
    match justify {
        Justify::Start => JustifyContent::START,
        Justify::End => JustifyContent::END,
        Justify::Center => JustifyContent::CENTER,
        Justify::SpaceBetween => JustifyContent::SPACE_BETWEEN,
        Justify::SpaceAround => JustifyContent::SPACE_AROUND,
        Justify::SpaceEvenly => JustifyContent::SPACE_EVENLY,
    }
}
