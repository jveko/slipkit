//! Positions the leaves of a document for a printer profile.
//!
//! A leaf is any node that is not a container (column or row): text, a divider,
//! a spacer, an image, a QR code, a barcode, or a control node.
//!
//! A dot is the smallest mark the printer can make. Its size comes from the
//! printer's resolution. All sizes and positions here are in dots.
//!
//! A cell is one character slot: the width and height a font gives a character,
//! as reported by [`Profile::cell`].
//!
//! Layout turns a [`Document`] and a [`Profile`] into a flat, depth-first list
//! of placed leaves in printer dots. It is the only source of geometry: widths,
//! heights, absolute positions, wrapping and inherited text styles all come
//! from here. Coordinates are absolute printer dots from the top-left corner of
//! the grid, where the document starts.
//!
//! The grid is the width the layout fills: font A's column count times its cell
//! width, capped at the paper width the profile reports.
//!
//! Layout does not validate. It clamps out-of-range values such as percentages,
//! magnification and zero cell overrides, and it saturates arithmetic, so every
//! document reachable through public fields produces a result. Containers are
//! sized by the taffy flexbox engine, which stays out of the public API.
//!
//! Control nodes (feed, cut, drawer, raw) take no space. They appear in the
//! output as zero-size leaves at x = 0, at the bottom of the previous sibling,
//! or at the top of the container's content when no sibling comes before them.
//!
//! A text leaf wraps at its box. When its `overflow` is a clip or an ellipsis,
//! each paragraph stays on one line and the line is trimmed to the box
//! instead; [`PlacedLeaf::truncated`] records that less than the content
//! printed.
//!
//! QR boxes are sized from byte-mode capacity, so they are an upper bound on
//! the symbol a printer may draw: numeric and alphanumeric modes can produce a
//! smaller symbol.

mod linebreak;
mod measure;
mod style;

pub use linebreak::{LineChunk, collapse_spaces, line_chunks};
pub(crate) use style::qr_size;

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;

use taffy::geometry::Size as TaffySize;
use taffy::prelude::TaffyMaxContent;
use taffy::style::{AlignItems as TaffyAlignItems, Dimension, FlexDirection, Style as TaffyStyle};
use taffy::{AvailableSpace, NodeId, TaffyTree, compute_leaf_layout};
use unicode_width::UnicodeWidthStr;

use crate::Profile;
use crate::model::{AlignItems, Document, Node};

/// The largest content height the layout places exactly, in dots.
///
/// This is 16,777,216 dots (2^24), about 2.1 km of paper at 203 dpi. The
/// layout arithmetic loses single-dot precision above it, so the print entry
/// points reject a taller result instead of placing it wrongly.
pub const MAX_DOTS: u32 = 1 << 24;

/// Returns the number of character cells `text` occupies on the printer grid.
///
/// A cell is one character slot of a font. CJK characters take two cells.
/// Combining, format and zero-width characters take none. Control characters
/// count one. The width of a string is not always the sum of its characters:
/// `©` followed by U+FE0F takes two cells. Layout and native lowering both use
/// this measure, so they agree.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::display_width;
///
/// assert_eq!(display_width("漢字"), 4);
/// assert_eq!(display_width("©\u{FE0F}"), 2);
/// ```
pub fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// The fitting request a container makes of a shaped text leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextFit {
    /// The narrowest width: the widest word alone.
    MinContent,
    /// Each paragraph on one line.
    MaxContent,
    /// Wrap to this width in dots.
    Width(u16),
}

/// A shaped measurement and the lines it produces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeasuredText {
    /// Width in dots of the widest line.
    pub width: u16,
    /// Wrapped lines, preserving their text.
    pub lines: Vec<String>,
    /// Minimum line box height in dots at the request's text size, including
    /// reserved room for ink above and below the cell. Layout divides it by the
    /// height magnification and rounds that division up, then multiplies the
    /// result by the magnification. The box is never smaller than this value
    /// or the size-one line advance times the magnification, and 0 is treated
    /// as 1.
    pub line_height: u16,
}

/// Measures shaped text for layout.
///
/// Layout calls this for a text leaf whose content is in a script that needs
/// shaping, such as Arabic, Hebrew or Thai. The implementation reads only cell
/// metrics from the profile and never its identity, so equal media give equal
/// measurements. Break lines with [`collapse_spaces`] and [`line_chunks`]: the
/// first normalizes each paragraph, the second reports the pieces between the
/// positions where the Unicode line-breaking rules allow a break. A run with no
/// break opportunity wider than the fit stays on one line; the caller that
/// draws the text reports a line wider than its box.
///
/// The measurement must be deterministic and monotonic in width. Layout
/// measures several times while sizing, and once more at the final width. It
/// keeps the sized height.
///
/// # Examples
///
/// ```
/// use slipkit_core::Profile;
/// use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
///
/// struct OneLine;
///
/// impl TextMeasure for OneLine {
///     fn measure_shaped(
///         &self,
///         text: &str,
///         _style: &TextStyle,
///         _profile: &Profile,
///         _fit: TextFit,
///     ) -> MeasuredText {
///         MeasuredText {
///             width: 60,
///             lines: vec![text.to_owned()],
///             line_height: 26,
///         }
///     }
/// }
/// ```
pub trait TextMeasure {
    /// Measures `text` for `fit`.
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText;
}

/// The grid and every placed leaf of a laid-out document.
///
/// Coordinates are absolute printer dots from the grid's top-left corner.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Layout<'a> {
    /// Native grid width in dots, the implicit root column.
    pub width: u16,
    /// Total content height in dots.
    ///
    /// Up to [`MAX_DOTS`] the height is exact. Above it the layout arithmetic
    /// loses single-dot precision, so the value is approximate and the print
    /// entry points reject the document.
    pub height: u32,
    /// Every leaf in document order (depth-first, parents before children).
    /// Control nodes are included with a zero-size box.
    pub leaves: Vec<PlacedLeaf<'a>>,
}

/// A leaf of a document, with its absolute box in printer dots.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PlacedLeaf<'a> {
    /// The [`Node`] this leaf came from.
    pub node: &'a crate::Node,
    /// The left edge, in printer dots from the grid's left edge.
    pub x: u16,
    /// The top edge, in printer dots from the document's start.
    pub y: u32,
    /// Box width in printer dots.
    pub width: u16,
    /// Box height in printer dots.
    pub height: u32,
    /// The [`TextStyle`] resolved for this leaf.
    pub style: TextStyle,
    /// The text leaf's lines after wrapping, or split only at newlines when
    /// [`TextStyle::wrap`] is false. A line `overflow` clipped or ellipsized is
    /// trimmed to its box here. Empty for every other node.
    pub lines: Vec<String>,
    /// Whether this text leaf prints less than its content because `overflow`
    /// clipped or ellipsized a line. False for every other node.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::layout::layout;
    /// use slipkit_core::model::Text;
    /// use slipkit_core::{Document, Node};
    /// # use slipkit_core::profile::{
    /// #     Capabilities, Media, MediaKind, PrinterFont, Profile, Protocol,
    /// # };
    /// # let profile = Profile {
    /// #     id: String::from("demo"),
    /// #     name: String::from("Demo"),
    /// #     vendor: String::new(),
    /// #     notes: String::new(),
    /// #     aliases: Vec::new(),
    /// #     protocol: Protocol::EscPos,
    /// #     media: Media {
    /// #         kind: MediaKind::Roll,
    /// #         dpi: Some(203),
    /// #         width_mm: None,
    /// #         width_dots: Some(384),
    /// #     },
    /// #     fonts: vec![PrinterFont {
    /// #         index: 0,
    /// #         name: String::from("Font A"),
    /// #         columns: 32,
    /// #         cell_width: None,
    /// #         cell_height: None,
    /// #     }],
    /// #     code_pages: Vec::new(),
    /// #     caps: Capabilities::default(),
    /// # };
    /// let document = Document::from_json(
    ///     r#"{"schema":1,"root":{"type":"text","content":"Kopi Senja Special",
    ///         "style":{"width":"12ch","overflow":"ellipsis"}}}"#,
    /// )?;
    /// let laid_out = layout(&document, &profile);
    /// assert_eq!(laid_out.leaves[0].lines, ["Kopi Senj..."]);
    /// assert!(laid_out.leaves[0].truncated);
    /// # Ok::<(), slipkit_core::Error>(())
    /// ```
    pub truncated: bool,
    /// Line stride in dots: the distance between line tops and the height of
    /// one line box. Cell text uses the profile line advance; shaped text uses
    /// the height magnification times the larger of the one-line advance and
    /// the measurer's size-one reserve. The leaf height and each line's `y`
    /// use this. Images, codes and controls use 0. A divider uses the cell
    /// text metrics.
    pub line_height: u16,
    /// Height of one line box in dots. For cell text it is the cell height
    /// times the height magnification. For shaped text it is the line stride.
    /// The band part height uses this. Images, codes and controls use 0. A
    /// divider uses the cell text metrics.
    pub line_box: u16,
    /// The module width in dots the barcode prints with, or `None` for every
    /// other node.
    ///
    /// [`layout`] and [`layout_with`] place every barcode at 3 dots. The print
    /// entry points thin a barcode to 2 dots when the document does not fit at
    /// the wider module. ESC/POS accepts 2 to 6 and StarPRNT accepts 2 to 4.
    pub barcode_module: Option<u8>,
}

/// The resolved text style of a leaf: its own style merged over the styles it
/// inherits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextStyle {
    /// Bold text.
    pub bold: bool,
    /// Underlined text.
    pub underline: bool,
    /// White text on black.
    pub invert: bool,
    /// Character magnification `[width, height]`, each from 1 to 8.
    pub size: [u8; 2],
    /// Printer font: a [`Font`](crate::model::Font).
    pub font: crate::model::Font,
    /// Horizontal alignment inside the box: a
    /// [`TextAlign`](crate::model::TextAlign).
    pub align: crate::model::TextAlign,
    /// Whether long text wraps onto more lines.
    pub wrap: bool,
    /// What happens to a line wider than its box. When it is `None`, `wrap`
    /// decides. When it is a clip or ellipsis, `wrap` is false and the layout
    /// trims each line to the box.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::layout::TextStyle;
    /// use slipkit_core::model::Overflow;
    ///
    /// let style = TextStyle {
    ///     overflow: Some(Overflow::Ellipsis),
    ///     ..TextStyle::default()
    /// };
    /// assert_eq!(style.overflow, Some(Overflow::Ellipsis));
    /// ```
    pub overflow: Option<crate::model::Overflow>,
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
            overflow: None,
        }
    }
}

/// How much clear space a layout pass reserves around codes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Quiet {
    /// Vertical clear space for every QR, plus horizontal clear space on a
    /// side a code shares with an ink-bearing sibling.
    Full,
    /// Vertical clear space for every QR, with no horizontal clear space.
    Reduced,
}

/// The result of one layout pass.
pub(crate) struct LayoutRun<'a> {
    /// The placed leaves of the pass.
    pub(crate) layout: Layout<'a>,
    /// The codes that reserved clear space beside an ink-bearing sibling.
    pub(crate) quiet_nodes: Vec<*const Node>,
}

/// The profile, measurer, grid and quiet policy shared by one layout pass.
struct Pass<'p, 'm> {
    /// The printer profile the layout fills.
    profile: &'p Profile,
    /// The shaped text measurer, present only for [`layout_with`].
    measurer: Option<&'m dyn TextMeasure>,
    /// The grid width in dots.
    grid: u16,
    /// How much clear space codes reserve.
    quiet: Quiet,
    /// The module width chosen for a barcode, by node pointer.
    module_plan: &'p BTreeMap<*const Node, u8>,
    /// The codes that reserve clear space on a side.
    quiet_nodes: RefCell<Vec<*const Node>>,
}

/// What a container knows about how it places its children.
#[derive(Clone, Copy)]
struct Parent {
    /// Whether the container lays its children out in a row.
    is_row: bool,
    /// The container's raw `align_items`, defaulting to stretch.
    align: AlignItems,
    /// Whether any ancestor lays its children out in a row.
    in_row: bool,
    /// Whether a row ancestor has an ink-bearing sibling on the left of this
    /// branch.
    faces_left: bool,
    /// Whether a row ancestor has an ink-bearing sibling on the right of this
    /// branch.
    faces_right: bool,
}

/// The intrinsic pixel size of an image leaf.
#[derive(Clone, Copy)]
struct ImageInput {
    /// Pixel width from the image header.
    width: u32,
    /// Pixel height from the image header.
    height: u32,
}

/// The taffy context of one leaf: its node, resolved style and text inputs.
struct LeafContext<'a> {
    /// The document node this leaf came from.
    node: &'a Node,
    /// Resolved inherited text style.
    style: TextStyle,
    /// Text measurement inputs, present only for text leaves.
    text: Option<measure::TextInput<'a>>,
    /// Image measurement inputs, present only for images with a readable
    /// header.
    image: Option<ImageInput>,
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

/// Lays out every leaf of a document for a printer profile.
///
/// Coordinates are absolute printer dots. Text is wrapped at the final box
/// width, or trimmed to it when `overflow` asks for a clip or an ellipsis, and
/// control nodes become zero-size leaves in document order.
///
/// The layout is exact up to [`MAX_DOTS`] dots. A taller document is still
/// laid out and returned with its computed height, which is no longer exact.
/// The print entry points reject a document above the limit instead of
/// printing it.
///
/// Text in a script that needs shaping is measured by display cells, like
/// every other text. Use [`layout_with`] to measure it with shaped widths.
///
/// Every barcode is placed at a 3-dot module. The print entry points may print
/// a barcode at 2 dots when the document does not fit at the wider module.
///
/// Clear space beside a code is reserved where the code has an ink-bearing
/// neighbor beside it in a row, and this pass always reserves it. The print
/// entry points may print the same document without that horizontal clear
/// space when the document fits better without it; the vertical clear space of
/// a QR code is always reserved.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::layout;
/// use slipkit_core::model::Text;
/// use slipkit_core::{Document, Node};
/// # use slipkit_core::profile::{
/// #     Capabilities, Media, MediaKind, PrinterFont, Profile, Protocol,
/// # };
/// # let profile = Profile {
/// #     id: String::from("demo"),
/// #     name: String::from("Demo"),
/// #     vendor: String::new(),
/// #     notes: String::new(),
/// #     aliases: Vec::new(),
/// #     protocol: Protocol::EscPos,
/// #     media: Media {
/// #         kind: MediaKind::Roll,
/// #         dpi: Some(203),
/// #         width_mm: None,
/// #         width_dots: Some(384),
/// #     },
/// #     fonts: vec![PrinterFont {
/// #         index: 0,
/// #         name: String::from("Font A"),
/// #         columns: 32,
/// #         cell_width: None,
/// #         cell_height: None,
/// #     }],
/// #     code_pages: Vec::new(),
/// #     caps: Capabilities::default(),
/// # };
/// // A profile usually comes from `profile::by_id`.
/// let document = Document::new(Node::Text(Text {
///     content: String::from("Hello"),
///     style: Default::default(),
/// }));
///
/// let laid_out = layout(&document, &profile);
/// assert_eq!((laid_out.width, laid_out.leaves[0].width), (384, 384));
/// assert_eq!(laid_out.leaves[0].lines, ["Hello"]);
/// ```
pub fn layout<'a>(document: &'a Document, profile: &Profile) -> Layout<'a> {
    layout_pass(document, profile, None, Quiet::Full, &BTreeMap::new()).layout
}

/// Lays out every leaf of a document with shaped text measurement.
///
/// This behaves like [`layout`], except that a text leaf whose content is in a
/// script that needs shaping is measured through `measurer`. Every wrapped line
/// of such a leaf is shaped, including a line that holds only Latin words. The
/// text leaf's lines come from the measurer, and its line box is the line
/// stride.
///
/// Text without shaped characters is measured by display cells and never
/// reaches the measurer.
///
/// Every barcode is placed at a 3-dot module. The print entry points may print
/// a barcode at 2 dots when the document does not fit at the wider module.
///
/// Clear space beside a code follows the same rule as [`layout`]: it is
/// reserved where the code has an ink-bearing neighbor beside it in a row,
/// and this pass always reserves it. The print entry points may print without
/// it when the document fits better without it.
///
/// The layout is exact up to [`MAX_DOTS`] dots. A taller document is still
/// laid out and returned with its computed height, which is no longer exact.
/// The print entry points reject a document above the limit instead of
/// printing it.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::{
///     MeasuredText, TextFit, TextMeasure, TextStyle, layout_with,
/// };
/// use slipkit_core::model::Text;
/// use slipkit_core::{Document, Node};
/// # use slipkit_core::profile::{
/// #     Capabilities, Media, MediaKind, PrinterFont, Profile, Protocol,
/// # };
/// # let profile = Profile {
/// #     id: String::from("demo"),
/// #     name: String::from("Demo"),
/// #     vendor: String::new(),
/// #     notes: String::new(),
/// #     aliases: Vec::new(),
/// #     protocol: Protocol::EscPos,
/// #     media: Media {
/// #         kind: MediaKind::Roll,
/// #         dpi: Some(203),
/// #         width_mm: None,
/// #         width_dots: Some(384),
/// #     },
/// #     fonts: vec![PrinterFont {
/// #         index: 0,
/// #         name: String::from("Font A"),
/// #         columns: 32,
/// #         cell_width: None,
/// #         cell_height: None,
/// #     }],
/// #     code_pages: Vec::new(),
/// #     caps: Capabilities::default(),
/// # };
/// struct OneLine;
///
/// impl TextMeasure for OneLine {
///     fn measure_shaped(
///         &self,
///         text: &str,
///         _style: &TextStyle,
///         _profile: &Profile,
///         _fit: TextFit,
///     ) -> MeasuredText {
///         MeasuredText {
///             width: 60,
///             lines: vec![text.to_owned()],
///             line_height: 26,
///         }
///     }
/// }
///
/// let document = Document::new(Node::Text(Text {
///     content: String::from("مرحبا"),
///     style: Default::default(),
/// }));
///
/// let laid_out = layout_with(&document, &profile, &OneLine);
/// assert_eq!(laid_out.leaves[0].lines, ["مرحبا"]);
/// assert_eq!(laid_out.leaves[0].line_box, 34);
/// assert_eq!(laid_out.leaves[0].line_height, 34);
/// ```
pub fn layout_with<'a>(
    document: &'a Document,
    profile: &Profile,
    measurer: &dyn TextMeasure,
) -> Layout<'a> {
    layout_pass(
        document,
        profile,
        Some(measurer),
        Quiet::Full,
        &BTreeMap::new(),
    )
    .layout
}

/// Lays out a document for a quiet policy and barcode module plan, measuring
/// shaped text when a measurer is present.
pub(crate) fn layout_pass<'a>(
    document: &'a Document,
    profile: &Profile,
    measurer: Option<&dyn TextMeasure>,
    quiet: Quiet,
    module_plan: &BTreeMap<*const Node, u8>,
) -> LayoutRun<'a> {
    let grid = style::grid_width(profile);
    let pass = Pass {
        profile,
        measurer,
        grid,
        quiet,
        module_plan,
        quiet_nodes: RefCell::new(Vec::new()),
    };
    let default_style = TextStyle::default();
    let mut tree: TaffyTree<LeafContext<'a>> = TaffyTree::new();
    let mut entries = BTreeMap::new();
    let root_id = build_subtree(
        &mut tree,
        &mut entries,
        &document.root,
        &default_style,
        &pass,
        Parent {
            is_row: false,
            align: AlignItems::Stretch,
            in_row: false,
            faces_left: false,
            faces_right: false,
        },
    );

    let Some(root_id) = root_id else {
        return LayoutRun {
            layout: Layout {
                width: grid,
                height: 0,
                leaves: alloc::vec![PlacedLeaf {
                    node: &document.root,
                    x: 0,
                    y: 0,
                    width: 0,
                    height: 0,
                    style: default_style,
                    lines: Vec::new(),
                    truncated: false,
                    line_height: 0,
                    line_box: 0,
                    barcode_module: None,
                }],
            },
            quiet_nodes: Vec::new(),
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
                if let Some(image) = context.image {
                    let width = known
                        .width
                        .or(match available.width {
                            AvailableSpace::Definite(width) => Some(width),
                            _ => None,
                        })
                        .unwrap_or_else(|| {
                            f32::from(u16::try_from(image.width).unwrap_or(u16::MAX).min(grid))
                        });
                    let height = if width <= 0.0 {
                        0.0
                    } else {
                        floor((width * image.height as f32 / image.width as f32) + 0.5).max(1.0)
                    };
                    return TaffySize { width, height };
                }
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
                let size = if text.shaped {
                    let Some(measurer) = pass.measurer else {
                        return TaffySize::ZERO;
                    };
                    measure::measure_shaped(
                        text,
                        &context.style,
                        pass.profile,
                        measurer,
                        request,
                        pass.grid,
                    )
                } else {
                    measure::measure(text, &context.style, request)
                };
                TaffySize {
                    width: f32::from(size.width),
                    height: size.height as f32,
                }
            },
        )
    })
    .expect("layout tree");

    let mut leaves = Vec::new();
    emit_leaves(&tree, &entries, root_id, 0, 0, &pass, &mut leaves);
    let height = round_height(tree.layout(root).expect("implicit root").size.height);
    LayoutRun {
        layout: Layout {
            width: grid,
            height,
            leaves,
        },
        quiet_nodes: pass.quiet_nodes.into_inner(),
    }
}

/// Whether a sibling node puts ink on the paper.
///
/// A spacer and a control node take space or an action but draw nothing; every
/// other kind is ink-bearing, including a container.
fn ink_bearing(node: &Node) -> bool {
    !matches!(
        node,
        Node::Spacer(_) | Node::Feed(_) | Node::Cut(_) | Node::Drawer(_) | Node::Raw(_)
    )
}

/// The module width a barcode prints with in one layout pass.
///
/// A barcode without a plan entry uses 3 dots.
fn planned_module(node: &Node, plan: &BTreeMap<*const Node, u8>) -> u8 {
    plan.get(&(node as *const Node)).copied().unwrap_or(3)
}

/// Builds the taffy subtree for a node, returning `None` for a control.
fn build_subtree<'a>(
    tree: &mut TaffyTree<LeafContext<'a>>,
    entries: &mut BTreeMap<usize, Vec<Entry<'a>>>,
    node: &'a Node,
    parent_style: &TextStyle,
    pass: &Pass<'_, '_>,
    parent: Parent,
) -> Option<NodeId> {
    let raw_style = style::node_style(node)?;
    let style = style::resolve_style(parent_style, raw_style);

    if let Node::Column(container) | Node::Row(container) = node {
        let is_row = matches!(node, Node::Row(_));
        let child_align = container.style.align_items.unwrap_or(AlignItems::Stretch);
        let mut children = Vec::new();
        let mut list = Vec::new();
        for (index, child) in container.children.iter().enumerate() {
            let (row_left, row_right) = if is_row {
                (
                    container.children[..index].iter().any(ink_bearing),
                    container.children[index + 1..].iter().any(ink_bearing),
                )
            } else {
                (false, false)
            };
            let child_parent = Parent {
                is_row,
                align: child_align,
                in_row: parent.in_row || is_row,
                faces_left: parent.faces_left || row_left,
                faces_right: parent.faces_right || row_right,
            };
            match build_subtree(tree, entries, child, &style, pass, child_parent) {
                Some(id) => {
                    children.push(id);
                    list.push(Entry::Node(id));
                }
                None => list.push(Entry::Control { node: child, style }),
            }
        }
        let (taffy_style, horizontal_quiet) = style::taffy_style(node, style, pass, parent, None);
        if horizontal_quiet {
            pass.quiet_nodes.borrow_mut().push(node as *const Node);
        }
        let id = tree
            .new_with_children(taffy_style, &children)
            .expect("container tree node");
        entries.insert(usize::from(id), list);
        return Some(id);
    }

    let text = if let Node::Text(text) = node {
        Some(measure::TextInput {
            content: &text.content,
            cell_width: pass.profile.cell(style.font).width,
            line_advance: pass.profile.line_advance(style.font, style.size[1]),
            shaped: pass.measurer.is_some() && crate::text::needs_shaping(&text.content),
        })
    } else {
        None
    };
    let intrinsic = match node {
        Node::Image(image) => {
            crate::image::decode(&image.data).and_then(|bytes| crate::image::probe(&bytes))
        }
        _ => None,
    };
    let (taffy_style, horizontal_quiet) = style::taffy_style(node, style, pass, parent, intrinsic);
    if horizontal_quiet {
        pass.quiet_nodes.borrow_mut().push(node as *const Node);
    }
    let image = intrinsic.map(|(width, height)| ImageInput { width, height });
    let context = LeafContext {
        node,
        style,
        text,
        image,
    };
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
    pass: &Pass<'_, '_>,
    leaves: &mut Vec<PlacedLeaf<'a>>,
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
                    emit_leaves(tree, entries, child, x, y, pass, leaves);
                    let child_layout = tree.layout(child).expect("laid out child");
                    let child_y = y.saturating_add(child_layout.location.y as i32);
                    last_bottom = Some(child_y.saturating_add(child_layout.size.height as i32));
                }
                Entry::Control { node, style } => leaves.push(PlacedLeaf {
                    node,
                    x: 0,
                    y: clamp_y(last_bottom.unwrap_or(content_top)),
                    width: 0,
                    height: 0,
                    style: *style,
                    lines: Vec::new(),
                    truncated: false,
                    line_height: 0,
                    line_box: 0,
                    barcode_module: None,
                }),
            }
        }
        return;
    }

    let context = tree.get_node_context(id).expect("leaf context");
    let width = round_width(layout.size.width);
    let height = round_height(layout.size.height);
    let (lines, line_height, line_box, truncated) = match context.text.as_ref() {
        Some(input) if input.shaped => {
            let measurer = pass.measurer.expect("shaped text needs a measurer");
            let fit = truncate_dots(layout.size.width);
            let measured = measurer.measure_shaped(
                input.content,
                &context.style,
                pass.profile,
                TextFit::Width(fit),
            );
            let stride = measure::shaped_stride(&measured, pass.profile, &context.style);
            let (lines, truncated) = measure::trim_shaped_lines(
                measured.lines,
                &context.style,
                pass.profile,
                measurer,
                fit,
            );
            (lines, stride, stride, truncated)
        }
        Some(input) => {
            let cells = u32::from(input.cell_width) * u32::from(context.style.size[0]);
            let columns = measure::columns_for_width(width, cells, context.style.overflow);
            let (stride, box_height) = measure::cell_metrics(pass.profile, &context.style);
            let (lines, truncated) = measure::wrap_with_flag(input, &context.style, columns);
            (lines, stride, box_height, truncated)
        }
        None if matches!(context.node, Node::Divider(_)) => {
            let (stride, box_height) = measure::cell_metrics(pass.profile, &context.style);
            (Vec::new(), stride, box_height, false)
        }
        None => (Vec::new(), 0, 0, false),
    };
    let barcode_module = match context.node {
        Node::Barcode(_) => Some(planned_module(context.node, pass.module_plan)),
        _ => None,
    };
    leaves.push(PlacedLeaf {
        node: context.node,
        x: clamp_x(x),
        y: clamp_y(y),
        width,
        height,
        style: context.style,
        lines,
        truncated,
        line_height,
        line_box,
        barcode_module,
    });
}

/// Truncates a non-negative value toward zero.
///
/// `f32::floor` needs the standard library, so this stands in for it in the
/// image height expression.
fn floor(value: f32) -> f32 {
    (value as u32) as f32
}

/// Rounds a laid-out width in taffy dots to a `u16`, saturating.
fn round_width(value: f32) -> u16 {
    (value.max(0.0) + 0.5).min(f32::from(u16::MAX)) as u16
}

/// Rounds a laid-out height in taffy dots to a `u32`, saturating.
///
/// The conversion stops at `u32::MAX` rather than at the exactness limit, so a
/// height above that limit stays visible to the check in the lowering step.
///
/// The fraction is compared after truncation. Adding 0.5 first would round an
/// odd integer near 2^24 up by one dot, inside the range that is meant to be
/// exact.
fn round_height(value: f32) -> u32 {
    let value = value.max(0.0);
    let whole = value as u32;
    if value - whole as f32 >= 0.5 {
        whole.saturating_add(1)
    } else {
        whole
    }
}

/// Clamps a signed absolute x to `0..=u16::MAX`.
fn clamp_x(value: i32) -> u16 {
    value.clamp(0, i32::from(u16::MAX)) as u16
}

/// Clamps a signed absolute y to `0..=i32::MAX`.
fn clamp_y(value: i32) -> u32 {
    value.max(0) as u32
}

/// Truncates a measure constraint to whole dots.
///
/// The epsilon absorbs f32 rounding so a width that is mathematically integral
/// is not truncated a dot below it.
fn truncate_dots(value: f32) -> u16 {
    (value.max(0.0) + 1e-3).min(f32::from(u16::MAX)) as u16
}

#[cfg(test)]
mod tests {
    use super::round_height;

    #[test]
    fn a_height_above_the_exact_limit_is_not_flattened() {
        assert_eq!(round_height(17_000_000.0), 17_000_000);
    }

    #[test]
    fn a_height_in_the_exact_range_keeps_its_value() {
        // Odd integers near 2^24 are still exact, so adding 0.5 first would
        // round them up by one dot.
        assert_eq!(round_height(8_388_609.0), 8_388_609);
        assert_eq!(round_height(16_777_215.0), 16_777_215);
    }

    #[test]
    fn a_partial_dot_height_rounds_to_the_nearest_dot() {
        assert_eq!(round_height(30.5), 31);
        assert_eq!(round_height(30.25), 30);
        assert_eq!(round_height(1e30), u32::MAX);
    }
}
