//! Positions the leaves of a document for a printer profile.
//!
//! Layout turns a validated [`Document`] and a [`Profile`] into a flat,
//! depth-first list of placed leaves in printer dots. It is the only source of
//! geometry: widths, heights, absolute positions, wrapping and inherited text
//! styles all come from here.
//!
//! QR boxes are sized from byte-mode capacity, so they are an upper bound on the
//! symbol a printer may draw: numeric and alphanumeric modes can produce a
//! smaller symbol.

mod measure;
mod style;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use taffy::geometry::Size as TaffySize;
use taffy::prelude::TaffyMaxContent;
use taffy::style::{AlignItems as TaffyAlignItems, Dimension, FlexDirection, Style as TaffyStyle};
use taffy::{AvailableSpace, NodeId, TaffyTree, compute_leaf_layout};

use crate::Profile;
use crate::model::{Document, Node};

/// Result of laying out a document: the grid and every placed leaf.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout<'a> {
    /// Native grid width in dots, the implicit root column.
    pub width: u16,
    /// Total content height in dots.
    pub height: u16,
    /// Placed leaves in document order (depth-first pre-order).
    pub leaves: Vec<Placed<'a>>,
}

/// One leaf of the document with its absolute box.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed<'a> {
    /// The node this leaf came from.
    pub node: &'a crate::Node,
    /// Absolute left edge in printer dots.
    pub x: u16,
    /// Absolute top edge in printer dots.
    pub y: u16,
    /// Box width in printer dots.
    pub width: u16,
    /// Box height in printer dots.
    pub height: u16,
    /// Inherited text style resolved for this node.
    pub style: TextStyle,
    /// Wrapped lines for text leaves; empty for every other node.
    pub lines: Vec<String>,
}

/// Text style inherited by a leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    /// Bold text.
    pub bold: bool,
    /// Underlined text.
    pub underline: bool,
    /// White text on black.
    pub invert: bool,
    /// Character magnification `[width, height]`, each 1–8.
    pub size: [u8; 2],
    /// Printer font.
    pub font: crate::model::Font,
    /// Horizontal alignment inside the box.
    pub align: crate::model::TextAlign,
    /// Whether long text wraps onto more lines.
    pub wrap: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            bold: false,
            underline: false,
            invert: false,
            size: [1, 1],
            font: crate::model::Font::A,
            align: crate::model::TextAlign::Left,
            wrap: true,
        }
    }
}

/// The taffy context of one leaf: its node, resolved style and text inputs.
struct LeafContext<'a> {
    /// The document node this leaf came from.
    node: &'a Node,
    /// Resolved inherited text style.
    style: TextStyle,
    /// Text measurement inputs, present only for text leaves.
    text: Option<measure::TextInput<'a>>,
}

/// One entry of a container's child list, in document order.
enum Entry<'a> {
    /// A child that is part of the taffy tree.
    Node(NodeId),
    /// A control node, which takes no layout space.
    Control {
        /// The control node.
        node: &'a Node,
        /// Inherited text style of the control.
        style: TextStyle,
    },
}

/// Lays out every leaf of `document` for `profile`.
pub fn layout<'a>(document: &'a Document, profile: &Profile) -> Layout<'a> {
    let grid = style::grid_width(profile);
    let default_style = TextStyle::default();
    let mut tree: TaffyTree<LeafContext<'a>> = TaffyTree::new();
    let mut entries = BTreeMap::new();
    let root_id = build_subtree(
        &mut tree,
        &mut entries,
        &document.root,
        &default_style,
        profile,
        grid,
        false,
    );

    let Some(root_id) = root_id else {
        return Layout {
            width: grid,
            height: 0,
            leaves: alloc::vec![Placed {
                node: &document.root,
                x: 0,
                y: 0,
                width: 0,
                height: 0,
                style: default_style,
                lines: Vec::new(),
            }],
        };
    };

    let root_style = TaffyStyle {
        flex_direction: FlexDirection::Column,
        size: TaffySize {
            width: Dimension::length(f32::from(grid)),
            height: Dimension::auto(),
        },
        align_items: TaffyAlignItems::STRETCH,
        ..TaffyStyle::default()
    };
    let root = tree
        .new_with_children(root_style, &[root_id])
        .expect("implicit root node");

    tree.compute_layout_with_measure(root, TaffySize::MAX_CONTENT, |inputs, _, context, style| {
        let context = context.as_deref();
        compute_leaf_layout(
            inputs,
            style,
            |_, _| 0.0,
            |known, available| {
                let Some(context) = context else {
                    return TaffySize::ZERO;
                };
                let Some(text) = context.text.as_ref() else {
                    return TaffySize::ZERO;
                };
                let request = match known.width {
                    Some(width) => measure::MeasureRequest::Definite(truncate_dots(width)),
                    None => match available.width {
                        AvailableSpace::MinContent => measure::MeasureRequest::MinContent,
                        AvailableSpace::MaxContent => measure::MeasureRequest::MaxContent,
                        AvailableSpace::Definite(width) => {
                            measure::MeasureRequest::Definite(truncate_dots(width))
                        }
                    },
                };
                let size = measure::measure(text, &context.style, request);
                TaffySize {
                    width: f32::from(size.width),
                    height: f32::from(size.height),
                }
            },
        )
    })
    .expect("layout tree");

    let mut leaves = Vec::new();
    emit_leaves(&tree, &entries, root_id, 0, 0, &mut leaves);
    let height = round_dots(tree.layout(root).expect("implicit root").size.height);
    Layout {
        width: grid,
        height,
        leaves,
    }
}

/// Builds the taffy subtree for a node, returning `None` for a control.
fn build_subtree<'a>(
    tree: &mut TaffyTree<LeafContext<'a>>,
    entries: &mut BTreeMap<usize, Vec<Entry<'a>>>,
    node: &'a Node,
    parent_style: &TextStyle,
    profile: &Profile,
    grid: u16,
    parent_is_row: bool,
) -> Option<NodeId> {
    let raw_style = style::node_style(node)?;
    let style = style::resolve_style(parent_style, raw_style);

    if let Node::Column(container) | Node::Row(container) = node {
        let is_row = matches!(node, Node::Row(_));
        let mut children = Vec::new();
        let mut list = Vec::new();
        for child in &container.children {
            match build_subtree(tree, entries, child, &style, profile, grid, is_row) {
                Some(id) => {
                    children.push(id);
                    list.push(Entry::Node(id));
                }
                None => list.push(Entry::Control { node: child, style }),
            }
        }
        let taffy_style = style::taffy_style(node, style, profile, grid, parent_is_row);
        let id = tree
            .new_with_children(taffy_style, &children)
            .expect("container tree node");
        entries.insert(usize::from(id), list);
        return Some(id);
    }

    let text = if let Node::Text(text) = node {
        Some(measure::TextInput {
            content: &text.content,
            cell_width: profile.cell(style.font).width,
            line_advance: profile.line_advance(style.font, style.size[1]),
        })
    } else {
        None
    };
    let taffy_style = style::taffy_style(node, style, profile, grid, parent_is_row);
    let context = LeafContext { node, style, text };
    Some(
        tree.new_leaf_with_context(taffy_style, context)
            .expect("leaf tree node"),
    )
}

/// Emits placed leaves in pre-order, accumulating absolute positions.
fn emit_leaves<'a>(
    tree: &TaffyTree<LeafContext<'a>>,
    entries: &BTreeMap<usize, Vec<Entry<'a>>>,
    id: NodeId,
    parent_x: i32,
    parent_y: i32,
    leaves: &mut Vec<Placed<'a>>,
) {
    let layout = tree.layout(id).expect("laid out node");
    let x = parent_x.saturating_add(layout.location.x as i32);
    let y = parent_y.saturating_add(layout.location.y as i32);

    if let Some(children) = entries.get(&usize::from(id)) {
        let content_top = y.saturating_add(layout.padding.top as i32);
        let mut last_bottom: Option<i32> = None;
        for entry in children {
            match entry {
                Entry::Node(child) => {
                    let child = *child;
                    emit_leaves(tree, entries, child, x, y, leaves);
                    let child_layout = tree.layout(child).expect("laid out child");
                    let child_y = y.saturating_add(child_layout.location.y as i32);
                    last_bottom = Some(child_y.saturating_add(child_layout.size.height as i32));
                }
                Entry::Control { node, style } => leaves.push(Placed {
                    node,
                    x: 0,
                    y: clamp_dots(last_bottom.unwrap_or(content_top)),
                    width: 0,
                    height: 0,
                    style: *style,
                    lines: Vec::new(),
                }),
            }
        }
        return;
    }

    let context = tree.get_node_context(id).expect("leaf context");
    let width = round_dots(layout.size.width);
    let height = round_dots(layout.size.height);
    let lines = if let Some(input) = context.text.as_ref() {
        let cells = u32::from(input.cell_width) * u32::from(context.style.size[0]);
        let cols = measure::columns_for_width(width, cells);
        measure::wrap(input, &context.style, cols)
    } else {
        Vec::new()
    };
    leaves.push(Placed {
        node: context.node,
        x: clamp_dots(x),
        y: clamp_dots(y),
        width,
        height,
        style: context.style,
        lines,
    });
}

/// Rounds a laid-out size in taffy dots to a `u16`, saturating.
fn round_dots(value: f32) -> u16 {
    (value.max(0.0) + 0.5).min(f32::from(u16::MAX)) as u16
}

/// Clamps a signed absolute position to `0..=u16::MAX`.
fn clamp_dots(value: i32) -> u16 {
    value.clamp(0, i32::from(u16::MAX)) as u16
}

/// Truncates a measure constraint to the box width in `u16`.
///
/// The epsilon absorbs f32 percent error so a width that is mathematically
/// integral is not truncated a dot below it.
fn truncate_dots(value: f32) -> u16 {
    (value.max(0.0) + 1e-3).min(f32::from(u16::MAX)) as u16
}
