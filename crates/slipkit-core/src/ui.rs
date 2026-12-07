//! Typed builders for receipt documents.
//!
//! A receipt is a [`Document`]: a tree of nodes serialized as JSON. This
//! module builds the same tree from Rust with one builder per node type and
//! chained setters for every style and node field. A builder converts into a
//! [`Node`], so builders and model structs mix freely inside one tree.
//!
//! [`Receipt`] wraps a whole document. [`Receipt::new`] starts with an empty
//! column root, and [`Receipt::child`] appends to it. [`table`] gives every row
//! the same column widths so the columns line up.
//!
//! Setters do not validate ranges. A size of zero, a QR module of zero, a
//! barcode height of zero or a drawer pin of three produces a document that
//! fails [`Document::validate`] with the node path. This keeps the builders
//! infallible and keeps every range rule in one place.
//!
//! Image data and raw bytes are base64 strings in the JSON document.
//! [`image_bytes`] takes bytes and encodes them once, and so do [`raw`]'s
//! `escpos` and `starprnt` setters, while [`image_base64`] stores a string the
//! caller already has. A raw payload that is already base64 goes through the
//! JSON document, because the raw builder takes bytes.
//!
//! The JSON document is the contract. A built document and the same JSON parse
//! to the same value, so a receipt can be written in Rust, stored as JSON and
//! printed by any binding.
//!
//! # Examples
//!
//! ```
//! use slipkit_core::ui::*;
//!
//! let receipt = Receipt::new()
//!     .child(text("KOPI SENJA").size(2, 2).bold())
//!     .child(divider())
//!     .child(text("Terima kasih"));
//!
//! assert_eq!(receipt.document().schema, 1);
//! ```
//!
//! [`Node`] comes from this module too, so builders and model nodes share one
//! array. The element type is spelled out because `.into()` alone leaves it
//! open:
//!
//! ```
//! use slipkit_core::ui::*;
//!
//! let children: [Node; 2] = [text("Kopi").into(), divider().into()];
//! let receipt = Receipt::new().children(children);
//! assert_eq!(receipt.to_json().unwrap().matches("\"type\":\"text\"").count(), 1);
//! ```

use alloc::string::String;
use alloc::vec::Vec;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

pub use crate::model::{
    AlignItems, BarcodeKind, CutMode, Dither, Ecc, Font, Hri, Justify, Length, Node, Overflow,
    TextAlign,
};
use crate::model::{
    Barcode, Container, Cut, Divider, Drawer, Feed, Image, Qr, Raw, Spacer, Style, Text,
};
use crate::{Document, Error};

/// Expands the setters shared by every builder that holds a [`Style`].
///
/// Each setter assigns one style field and returns the builder.
macro_rules! style_setters {
    () => {
        /// Sets the width of the node.
        #[must_use]
        pub fn width(mut self, width: impl Into<Length>) -> Self {
            self.style.width = Some(width.into());
            self
        }

        /// Sets how much free space the node takes, like CSS `flex-grow`.
        #[must_use]
        pub fn flex_grow(mut self, flex_grow: u16) -> Self {
            self.style.flex_grow = Some(flex_grow);
            self
        }

        /// Sets how much overflow the node gives up, like CSS `flex-shrink`.
        #[must_use]
        pub fn flex_shrink(mut self, flex_shrink: u16) -> Self {
            self.style.flex_shrink = Some(flex_shrink);
            self
        }

        /// Aligns the node on its container's cross axis.
        #[must_use]
        pub fn align_self(mut self, align_self: AlignItems) -> Self {
            self.style.align_self = Some(align_self);
            self
        }

        /// Sets the character magnification. Each value is from 1 to 8.
        #[must_use]
        pub fn size(mut self, width: u8, height: u8) -> Self {
            self.style.size = Some([width, height]);
            self
        }

        /// Turns bold text on.
        #[must_use]
        pub fn bold(mut self) -> Self {
            self.style.bold = Some(true);
            self
        }

        /// Turns bold text off.
        #[must_use]
        pub fn no_bold(mut self) -> Self {
            self.style.bold = Some(false);
            self
        }

        /// Turns underlining on.
        #[must_use]
        pub fn underline(mut self) -> Self {
            self.style.underline = Some(true);
            self
        }

        /// Turns underlining off.
        #[must_use]
        pub fn no_underline(mut self) -> Self {
            self.style.underline = Some(false);
            self
        }

        /// Turns inverted printing on.
        #[must_use]
        pub fn invert(mut self) -> Self {
            self.style.invert = Some(true);
            self
        }

        /// Turns inverted printing off.
        #[must_use]
        pub fn no_invert(mut self) -> Self {
            self.style.invert = Some(false);
            self
        }

        /// Selects the printer font.
        #[must_use]
        pub fn font(mut self, font: Font) -> Self {
            self.style.font = Some(font);
            self
        }

        /// Sets the horizontal alignment of text within its box.
        #[must_use]
        pub fn align(mut self, align: TextAlign) -> Self {
            self.style.align = Some(align);
            self
        }

        /// Turns line wrapping on.
        #[must_use]
        pub fn wrap(mut self) -> Self {
            self.style.wrap = Some(true);
            self
        }

        /// Turns line wrapping off.
        #[must_use]
        pub fn no_wrap(mut self) -> Self {
            self.style.wrap = Some(false);
            self
        }

        /// Sets what happens to a line wider than its box.
        #[must_use]
        pub fn overflow(mut self, overflow: Overflow) -> Self {
            self.style.overflow = Some(overflow);
            self
        }
    };
}

/// Expands the setters that only apply to containers.
macro_rules! container_setters {
    () => {
        /// Sets how children are distributed along the main axis.
        #[must_use]
        pub fn justify(mut self, justify: Justify) -> Self {
            self.style.justify = Some(justify);
            self
        }

        /// Sets how children are aligned on the cross axis.
        #[must_use]
        pub fn align_items(mut self, align_items: AlignItems) -> Self {
            self.style.align_items = Some(align_items);
            self
        }

        /// Sets the space between children.
        #[must_use]
        pub fn gap(mut self, gap: impl Into<Length>) -> Self {
            self.style.gap = Some(gap.into());
            self
        }

        /// Sets the space inside the container on every side.
        #[must_use]
        pub fn padding(mut self, padding: impl Into<Length>) -> Self {
            self.style.padding = Some(padding.into());
            self
        }
    };
}

/// Expands the child methods shared by containers.
macro_rules! container_children {
    () => {
        /// Adds one child node.
        #[must_use]
        pub fn child(mut self, child: impl Into<Node>) -> Self {
            self.children.push(child.into());
            self
        }

        /// Adds every child from an iterator, in order.
        #[must_use]
        pub fn children<I, T>(mut self, children: I) -> Self
        where
            I: IntoIterator<Item = T>,
            T: Into<Node>,
        {
            self.children
                .extend(children.into_iter().map(|child| child.into()));
            self
        }
    };
}

/// Implements `From<Builder> for Node` through each builder's `into_node`.
macro_rules! impl_into_node {
    ($($builder:ty),+ $(,)?) => {
        $(
            impl From<$builder> for Node {
                fn from(builder: $builder) -> Self {
                    builder.into_node()
                }
            }
        )+
    };
}

/// Builds a text node.
///
/// The content may contain line breaks. Other control characters are not
/// allowed and fail validation.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
/// use slipkit_core::Node;
///
/// let node: Node = text("KOPI SENJA").size(2, 2).bold().into();
/// assert!(matches!(node, Node::Text(_)));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBuilder {
    content: String,
    style: Style,
}

impl TextBuilder {
    style_setters!();

    fn into_node(self) -> Node {
        Node::Text(Text {
            content: self.content,
            style: self.style,
        })
    }
}

/// Builds a divider node.
///
/// A divider prints a full-width line. The fill character defaults to `-`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DividerBuilder {
    fill: Option<char>,
    style: Style,
}

impl DividerBuilder {
    style_setters!();

    /// Sets the character that fills the line. It must be printable.
    #[must_use]
    pub fn fill(mut self, fill: char) -> Self {
        self.fill = Some(fill);
        self
    }

    fn into_node(self) -> Node {
        Node::Divider(Divider {
            fill: self.fill,
            style: self.style,
        })
    }
}

/// Builds a spacer node: flexible empty space.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpacerBuilder {
    style: Style,
}

impl SpacerBuilder {
    style_setters!();

    fn into_node(self) -> Node {
        Node::Spacer(Spacer { style: self.style })
    }
}

/// Builds an image node.
///
/// The image data is standard padded base64. [`image_bytes`] encodes PNG or
/// JPEG bytes, and [`image_base64`] stores a base64 string that the caller
/// already has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageBuilder {
    data: String,
    target_width: Option<u16>,
    dither: Option<Dither>,
    style: Style,
}

impl ImageBuilder {
    style_setters!();

    /// Sets the target width in dots.
    ///
    /// A [`width`](ImageBuilder::width) on the style takes precedence. The
    /// height follows the image's aspect ratio.
    #[must_use]
    pub fn target_width(mut self, target_width: u16) -> Self {
        self.target_width = Some(target_width);
        self
    }

    /// Sets how gray levels become black and white dots.
    #[must_use]
    pub fn dither(mut self, dither: Dither) -> Self {
        self.dither = Some(dither);
        self
    }

    fn into_node(self) -> Node {
        Node::Image(Image {
            data: self.data,
            width: self.target_width,
            dither: self.dither,
            style: self.style,
        })
    }
}

/// Builds a QR code node.
///
/// The data must be non-empty and fit the error correction level's capacity.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrBuilder {
    data: String,
    module: Option<u8>,
    ecc: Option<Ecc>,
    style: Style,
}

impl QrBuilder {
    style_setters!();

    /// Sets the size of one module in dots, from 1 to 16.
    #[must_use]
    pub fn module(mut self, module: u8) -> Self {
        self.module = Some(module);
        self
    }

    /// Sets the error correction level.
    #[must_use]
    pub fn ecc(mut self, ecc: Ecc) -> Self {
        self.ecc = Some(ecc);
        self
    }

    fn into_node(self) -> Node {
        Node::Qr(Qr {
            data: self.data,
            module: self.module,
            ecc: self.ecc,
            style: self.style,
        })
    }
}

/// Builds a one-dimensional barcode node.
///
/// The payload rules depend on the symbology, like the JSON document's rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BarcodeBuilder {
    kind: BarcodeKind,
    data: String,
    height: Option<u16>,
    hri: Option<Hri>,
    style: Style,
}

impl BarcodeBuilder {
    style_setters!();

    /// Sets the bar height in dots, from 1 to 255.
    #[must_use]
    pub fn height(mut self, height: u16) -> Self {
        self.height = Some(height);
        self
    }

    /// Sets where the human-readable text goes.
    #[must_use]
    pub fn hri(mut self, hri: Hri) -> Self {
        self.hri = Some(hri);
        self
    }

    fn into_node(self) -> Node {
        Node::Barcode(Barcode {
            kind: self.kind,
            data: self.data,
            height: self.height,
            hri: self.hri,
            style: self.style,
        })
    }
}

/// Builds a feed node: blank lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedBuilder {
    lines: u8,
}

impl FeedBuilder {
    fn into_node(self) -> Node {
        Node::Feed(Feed { lines: self.lines })
    }
}

/// Builds a cut node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutBuilder {
    mode: Option<CutMode>,
}

impl CutBuilder {
    /// Sets the cut style. It defaults to a partial cut.
    #[must_use]
    pub fn mode(mut self, mode: CutMode) -> Self {
        self.mode = Some(mode);
        self
    }

    fn into_node(self) -> Node {
        Node::Cut(Cut { mode: self.mode })
    }
}

/// Builds a drawer node: opens the cash drawer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawerBuilder {
    pin: Option<u8>,
}

impl DrawerBuilder {
    /// Sets the connector pin driving the drawer, 2 or 5.
    #[must_use]
    pub fn pin(mut self, pin: u8) -> Self {
        self.pin = Some(pin);
        self
    }

    fn into_node(self) -> Node {
        Node::Drawer(Drawer { pin: self.pin })
    }
}

/// Builds a raw command node.
///
/// A raw node sends bytes to the active printer protocol unchanged. The
/// setters take the bytes and encode them as standard padded base64, which is
/// the JSON form of the `escpos` and `starprnt` fields.
///
/// At least one protocol needs bytes. The node takes no layout space and
/// cannot be inside a row. Keep each payload a complete command, because an
/// incomplete command makes the printer read the bytes slipkit sends next as
/// its parameters.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
/// use slipkit_core::Node;
///
/// let node: Node = raw().escpos(&[0x1B, 0x40]).starprnt(&[0x1B, 0x40]).into();
/// assert!(matches!(node, Node::Raw(_)));
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RawBuilder {
    escpos: Option<Vec<u8>>,
    starprnt: Option<Vec<u8>>,
}

impl RawBuilder {
    /// Sends `bytes` to an ESC/POS printer.
    #[must_use]
    pub fn escpos(mut self, bytes: &[u8]) -> Self {
        self.escpos = Some(bytes.to_vec());
        self
    }

    /// Sends `bytes` to a StarPRNT printer.
    #[must_use]
    pub fn starprnt(mut self, bytes: &[u8]) -> Self {
        self.starprnt = Some(bytes.to_vec());
        self
    }

    fn into_node(self) -> Node {
        Node::Raw(Raw {
            escpos: self.escpos.map(|bytes| STANDARD.encode(bytes)),
            starprnt: self.starprnt.map(|bytes| STANDARD.encode(bytes)),
        })
    }
}

/// Builds a row node: children side by side.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
/// use slipkit_core::Node;
///
/// let node: Node = row()
///     .justify(Justify::SpaceBetween)
///     .children([text("Kopi"), text("12.000")])
///     .into();
/// assert!(matches!(node, Node::Row(_)));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowBuilder {
    style: Style,
    children: Vec<Node>,
}

impl RowBuilder {
    style_setters!();
    container_setters!();
    container_children!();

    fn into_node(self) -> Node {
        Node::Row(Container {
            style: self.style,
            children: self.children,
        })
    }
}

/// Builds a column node: children stacked vertically.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
/// use slipkit_core::Node;
///
/// let node: Node = column()
///     .gap(4)
///     .children([text("Kopi"), text("Teh")])
///     .into();
/// assert!(matches!(node, Node::Column(_)));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnBuilder {
    style: Style,
    children: Vec<Node>,
}

impl ColumnBuilder {
    style_setters!();
    container_setters!();
    container_children!();

    fn into_node(self) -> Node {
        Node::Column(Container {
            style: self.style,
            children: self.children,
        })
    }
}

impl_into_node!(
    TextBuilder,
    DividerBuilder,
    SpacerBuilder,
    ImageBuilder,
    QrBuilder,
    BarcodeBuilder,
    FeedBuilder,
    CutBuilder,
    DrawerBuilder,
    RawBuilder,
    RowBuilder,
    ColumnBuilder,
);

/// Starts a column: children stacked vertically.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
///
/// let receipt = Receipt::from(column().children([text("Kopi"), text("Teh")]));
/// assert_eq!(receipt.to_json().unwrap().matches("\"type\":\"text\"").count(), 2);
/// ```
pub fn column() -> ColumnBuilder {
    ColumnBuilder {
        style: Style::default(),
        children: Vec::new(),
    }
}

/// Starts a row: children side by side.
///
/// A row holds content only. Feed, cut, drawer and raw nodes act on the whole
/// line and fail validation inside a row.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
///
/// let receipt = Receipt::new().child(row().children([text("A"), text("B")]));
/// assert_eq!(receipt.document().schema, 1);
/// ```
pub fn row() -> RowBuilder {
    RowBuilder {
        style: Style::default(),
        children: Vec::new(),
    }
}

/// Starts a text node.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
///
/// let receipt = Receipt::new().child(text("KOPI SENJA").bold());
/// assert!(receipt.to_json().unwrap().contains("\"bold\":true"));
/// ```
pub fn text(content: impl Into<String>) -> TextBuilder {
    TextBuilder {
        content: content.into(),
        style: Style::default(),
    }
}

/// Starts a divider.
pub fn divider() -> DividerBuilder {
    DividerBuilder {
        fill: None,
        style: Style::default(),
    }
}

/// Starts a spacer.
pub fn spacer() -> SpacerBuilder {
    SpacerBuilder {
        style: Style::default(),
    }
}

/// Starts an image from PNG or JPEG bytes.
///
/// The bytes are standard padded base64 encoded once here. The JSON document
/// stores the base64 string.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
///
/// let receipt = Receipt::new().child(image_bytes(&[1, 2, 3]));
/// assert!(receipt.to_json().unwrap().contains("\"type\":\"image\""));
/// ```
pub fn image_bytes(bytes: &[u8]) -> ImageBuilder {
    ImageBuilder {
        data: STANDARD.encode(bytes),
        target_width: None,
        dither: None,
        style: Style::default(),
    }
}

/// Starts an image from a standard padded base64 string.
pub fn image_base64(data: impl Into<String>) -> ImageBuilder {
    ImageBuilder {
        data: data.into(),
        target_width: None,
        dither: None,
        style: Style::default(),
    }
}

/// Starts a QR code.
pub fn qr(data: impl Into<String>) -> QrBuilder {
    QrBuilder {
        data: data.into(),
        module: None,
        ecc: None,
        style: Style::default(),
    }
}

/// Starts a barcode with the given symbology.
pub fn barcode(kind: BarcodeKind, data: impl Into<String>) -> BarcodeBuilder {
    BarcodeBuilder {
        kind,
        data: data.into(),
        height: None,
        hri: None,
        style: Style::default(),
    }
}

/// Starts a feed of blank lines.
pub fn feed(lines: u8) -> FeedBuilder {
    FeedBuilder { lines }
}

/// Starts a cut.
pub fn cut() -> CutBuilder {
    CutBuilder { mode: None }
}

/// Starts a drawer opening.
pub fn drawer() -> DrawerBuilder {
    DrawerBuilder { pin: None }
}

/// Starts a raw command for the bytes of each printer protocol.
///
/// The bytes go to the printer unchanged. slipkit does not validate what they
/// do. Raw bytes are protocol-specific, so a document with a raw node is not
/// brand-independent by construction.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
///
/// let receipt = Receipt::new().child(raw().escpos(&[0x1B, 0x40]));
/// assert!(receipt.to_json().unwrap().contains("\"type\":\"raw\""));
/// ```
pub fn raw() -> RawBuilder {
    RawBuilder::default()
}

/// Builds a column of rows whose cells share the given column widths.
///
/// `widths[i]` becomes the style width of every cell in column `i`, so the
/// columns line up. The array length is the column count: a row with the wrong
/// number of cells is a compile error. A control node in a cell is left
/// unchanged and fails validation inside the row.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
///
/// let receipt = Receipt::from(table(
///     [Length::Chars(8), Length::Chars(8)],
///     [[text("Kopi").into(), text("12.000").into()]],
/// ));
/// assert!(receipt.to_json().unwrap().contains("\"width\":\"8ch\""));
/// ```
pub fn table<const N: usize>(
    widths: [Length; N],
    rows: impl IntoIterator<Item = [Node; N]>,
) -> ColumnBuilder {
    let mut table = column();
    for row in rows {
        let mut cells = Vec::new();
        for (cell, width) in row.into_iter().zip(widths) {
            cells.push(set_width(cell, width));
        }
        table.children.push(Node::Row(Container {
            style: Style::default(),
            children: cells,
        }));
    }
    table
}

/// Gives a content node the column width. Control nodes take no style.
fn set_width(mut node: Node, width: Length) -> Node {
    let style = match &mut node {
        Node::Column(container) | Node::Row(container) => &mut container.style,
        Node::Text(text) => &mut text.style,
        Node::Divider(divider) => &mut divider.style,
        Node::Spacer(spacer) => &mut spacer.style,
        Node::Image(image) => &mut image.style,
        Node::Qr(qr) => &mut qr.style,
        Node::Barcode(barcode) => &mut barcode.style,
        Node::Feed(_) | Node::Cut(_) | Node::Drawer(_) | Node::Raw(_) => return node,
    };
    style.width = Some(width);
    node
}

/// A whole receipt: a [`Document`] built node by node.
///
/// `Receipt` dereferences to [`Document`], so functions that take a document
/// take a receipt too.
///
/// # Examples
///
/// ```
/// use slipkit_core::ui::*;
///
/// let receipt = Receipt::new()
///     .child(text("Kopi"))
///     .child(cut());
/// assert_eq!(receipt.document().schema, 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Receipt {
    document: Document,
}

impl Receipt {
    /// Creates a receipt with an empty column root.
    #[must_use]
    pub fn new() -> Self {
        Self {
            document: Document::new(Node::Column(Container::default())),
        }
    }

    /// Creates a receipt around any root node.
    ///
    /// A root other than a column stays in place until a child is added. See
    /// [`child`](Receipt::child).
    #[must_use]
    pub fn root(root: impl Into<Node>) -> Self {
        Self {
            document: Document::new(root.into()),
        }
    }

    /// Appends a child node.
    ///
    /// On a column root the child goes last. On any other root the receipt
    /// replaces the root with a column holding the old root and then the child,
    /// so the old root's path becomes `root.children[0]`. Errors and report
    /// entries name that path.
    #[must_use]
    pub fn child(mut self, child: impl Into<Node>) -> Self {
        let child = child.into();
        if let Node::Column(container) = &mut self.document.root {
            container.children.push(child);
        } else {
            let old_root =
                core::mem::replace(&mut self.document.root, Node::Column(Container::default()));
            let mut container = Container::default();
            container.children.push(old_root);
            container.children.push(child);
            self.document.root = Node::Column(container);
        }
        self
    }

    /// Appends every child from an iterator, in order.
    #[must_use]
    pub fn children<I, T>(mut self, children: I) -> Self
    where
        I: IntoIterator<Item = T>,
        T: Into<Node>,
    {
        for child in children {
            self = self.child(child);
        }
        self
    }

    /// Parses and validates a receipt from JSON.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] when the input is not JSON or does not match the
    /// document shape. Returns [`Error::Schema`] when the document schema is not
    /// the supported version. Returns [`Error::Invalid`] when a node breaks a
    /// document rule.
    pub fn from_json(json: &str) -> Result<Self, Error> {
        Ok(Self {
            document: Document::from_json(json)?,
        })
    }

    /// Serializes the receipt to compact JSON.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] if serialization fails, which does not happen for
    /// a receipt.
    pub fn to_json(&self) -> Result<String, Error> {
        self.document.to_json()
    }

    /// Serializes the receipt to indented JSON.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] if serialization fails, which does not happen for
    /// a receipt.
    pub fn to_json_pretty(&self) -> Result<String, Error> {
        self.document.to_json_pretty()
    }

    /// Returns the document inside the receipt.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// Unwraps the receipt into its document.
    #[must_use]
    pub fn into_document(self) -> Document {
        self.document
    }
}

impl Default for Receipt {
    fn default() -> Self {
        Self::new()
    }
}

impl core::ops::Deref for Receipt {
    type Target = Document;

    fn deref(&self) -> &Document {
        &self.document
    }
}

impl AsRef<Document> for Receipt {
    fn as_ref(&self) -> &Document {
        &self.document
    }
}

impl From<Receipt> for Document {
    fn from(receipt: Receipt) -> Self {
        receipt.document
    }
}

impl From<Document> for Receipt {
    fn from(document: Document) -> Self {
        Self { document }
    }
}

impl From<ColumnBuilder> for Receipt {
    fn from(builder: ColumnBuilder) -> Self {
        Self {
            document: Document::new(builder.into_node()),
        }
    }
}
