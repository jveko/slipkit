//! Turns laid-out documents into protocol-neutral print operations.
//!
//! Lowering is the bridge between the geometry from [`layout`](crate::layout)
//! and the printer command languages: every position and size comes from the
//! layout, and this module only decides which [`Op`]s reproduce them.

use alloc::string::String;
use alloc::vec::Vec;

use crate::Document;
use crate::Error;
use crate::layout;
use crate::model::{CutMode, Node};
use crate::profile::{Profile, Protocol};
use crate::protocol::Op;

/// Selects how a document becomes printer commands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RenderMode {
    /// Prints each part natively when the profile supports it.
    ///
    /// Parts the native command set cannot express make [`to_ops`] return
    /// [`Error::Unsupported`].
    #[default]
    Auto,
    /// Draws the document as a bitmap of dots.
    ///
    /// Raster output is not implemented, so [`to_ops`] returns
    /// [`Error::Unsupported`] for this mode.
    Raster,
}

/// One emission point: a printable leaf at an absolute vertical position.
///
/// Leaves are ordered by `(y, index)`, where `index` is the leaf's position in
/// the layout, so position decides first and document order breaks ties.
struct Event {
    /// Absolute top edge in printer dots.
    y: u16,
    /// Index of the leaf in the layout.
    index: usize,
}

/// Lowers `document` to the operations `profile` executes.
///
/// Every position and size comes from [`layout`](crate::layout). Each band
/// becomes the ops that print it, and gaps between bands become
/// [`Op::FeedDots`] moves. The document is validated first, because documents
/// built in code bypass the checks [`Document::from_json`] performs.
///
/// # Errors
///
/// Returns [`Error::Invalid`] or [`Error::Schema`] when validation fails.
/// Returns [`Error::Unsupported`] when the mode is [`RenderMode::Raster`],
/// when the profile is not ESC/POS, when its dpi is outside 1 to 255, the
/// range of [`Op::MotionUnits`], or when a band cannot be printed with the
/// native commands. Examples are mixed fonts or sizes, a line wider than the
/// grid, overlapping text, unencodable text, Hebrew, Arabic or Thai text
/// (these scripts need shaping, which joins and reorders letters), and a QR
/// code or barcode that the profile cannot print.
///
/// # Examples
///
/// ```
/// # use slipkit_core::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
/// let profile = Profile {
///     id: "example".into(),
///     name: "Example".into(),
///     vendor: "Example".into(),
///     notes: String::new(),
///     protocol: Protocol::EscPos,
///     media: Media {
///         kind: MediaKind::Roll,
///         dpi: Some(203),
///         width_mm: None,
///         width_dots: Some(576),
///     },
///     fonts: Vec::new(),
///     code_pages: Vec::new(),
///     caps: Capabilities::default(),
/// };
/// let document = slipkit_core::Document::from_json(
///     r#"{"schema":1,"root":{"type":"feed","lines":1}}"#,
/// )?;
/// let ops = slipkit_core::to_ops(&document, &profile, slipkit_core::RenderMode::Auto)?;
/// assert!(matches!(ops.first(), Some(slipkit_core::protocol::Op::Init)));
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn to_ops(document: &Document, profile: &Profile, mode: RenderMode) -> Result<Vec<Op>, Error> {
    document.validate()?;

    match mode {
        RenderMode::Auto => {}
        RenderMode::Raster => return Err(unsupported("raster output is not supported")),
    }
    if profile.protocol != Protocol::EscPos {
        return Err(unsupported("StarPRNT is not supported"));
    }

    let dpi = u8::try_from(profile.dpi())
        .ok()
        .filter(|dpi| *dpi > 0)
        .ok_or_else(|| unsupported("printer dpi does not fit the motion-unit command"))?;

    let mut ops = Vec::new();
    ops.push(Op::Init);
    ops.push(Op::MotionUnits {
        horizontal: dpi,
        vertical: dpi,
    });

    let laid = layout::layout(document, profile);
    let mut cursor = 0_u32;
    for event in events(&laid.leaves) {
        if u32::from(event.y) > cursor {
            feed_dots(&mut ops, u32::from(event.y) - cursor);
        }
        let placed = &laid.leaves[event.index];
        match placed.node {
            Node::Feed(feed) => {
                if feed.lines > 0 {
                    ops.push(Op::FeedLines(feed.lines));
                }
            }
            Node::Cut(node) => cut(&mut ops, node.mode.unwrap_or(CutMode::Partial), profile),
            Node::Drawer(drawer) => {
                if profile.caps.pulse_standard {
                    ops.push(Op::Drawer {
                        pin: drawer.pin.unwrap_or(2),
                        on_ms: 100,
                        off_ms: 500,
                    });
                }
            }
            _ => return Err(unsupported("printing this node is not supported")),
        }
        cursor = advance_cursor(cursor, event.y, 0);
    }

    Ok(ops)
}

/// Collects printable leaves in emission order; spacers take no part.
fn events(leaves: &[layout::Placed<'_>]) -> Vec<Event> {
    let mut events: Vec<Event> = leaves
        .iter()
        .enumerate()
        .filter(|(_, placed)| !matches!(placed.node, Node::Spacer(_)))
        .map(|(index, placed)| Event { y: placed.y, index })
        .collect();
    events.sort_unstable_by_key(|event| (event.y, event.index));
    events
}

/// Moves the cursor to `top`, never backwards, and adds the printed height.
fn advance_cursor(cursor: u32, top: u16, advance: u32) -> u32 {
    cursor.max(u32::from(top)) + advance
}

/// Emits a gap as [`Op::FeedDots`] chunks of at most 255 motion units.
fn feed_dots(ops: &mut Vec<Op>, mut dots: u32) {
    while dots > 0 {
        let chunk = dots.min(255) as u8;
        ops.push(Op::FeedDots(chunk));
        dots -= u32::from(chunk);
    }
}

/// Emits a cut, falling back to the mode the profile supports.
fn cut(ops: &mut Vec<Op>, requested: CutMode, profile: &Profile) {
    let supported = |mode: CutMode| match mode {
        CutMode::Full => profile.caps.cut_full,
        CutMode::Partial => profile.caps.cut_partial,
    };
    let chosen = if supported(requested) {
        Some(requested)
    } else {
        let alternate = match requested {
            CutMode::Full => CutMode::Partial,
            CutMode::Partial => CutMode::Full,
        };
        supported(alternate).then_some(alternate)
    };

    match chosen {
        Some(mode) => {
            ops.push(Op::FeedLines(3));
            ops.push(Op::Cut(mode));
        }
        None => ops.push(Op::FeedLines(4)),
    }
}

/// Builds an unsupported-feature error.
fn unsupported(message: &str) -> Error {
    Error::Unsupported(String::from(message))
}
