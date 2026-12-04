//! Turns laid-out documents into protocol-neutral print operations.
//!
//! Lowering is the bridge between the geometry from [`layout`] and the printer
//! command languages: every position and size comes from the layout, and this
//! module only decides which [`Op`]s reproduce them.
//!
//! A *band* is a group of content boxes that overlap vertically, such as the
//! cells of one row. The printer prints a band in one pass, so the ops for a
//! band are emitted together and then the paper moves down by the height the
//! band printed.
//!
//! The grid is defined in [`layout`]: the width the layout fills,
//! [`Layout::width`](layout::Layout::width). One cell is the width and height a
//! font gives a character, as [`Profile::cell`] reports it. Text starts on cell
//! boundaries, and a code box must sit close to the left edge, the center or the
//! right edge of the grid. A box that does not fit the grid cannot be printed.
//!
//! Positions and sizes are in motion units: the smallest movement the printer
//! can command. Lowering sets one unit to one dot by sending the profile dpi in
//! [`Op::MotionUnits`] after [`Op::Init`]. It also cancels Kanji mode and selects
//! the USA character set first, so the profile's single-byte code pages read the
//! bytes as their tables say.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use unicode_width::UnicodeWidthChar;

use crate::Document;
use crate::Error;
use crate::codepage;
use crate::layout::{self, PlacedLeaf, TextStyle, display_width};
use crate::model::{CutMode, Ecc, Font, Hri, Node, TextAlign};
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

/// One emission point in the print stream.
///
/// Bands and controls are ordered by `(top, minimum document index)`, so
/// position decides first and document order breaks ties.
enum Emission {
    /// Content leaves sharing one band of strictly overlapping intervals.
    Band(Band),
    /// A control node at its placement.
    Control {
        /// Absolute top edge in printer dots.
        y: u16,
        /// Index of the leaf in the layout.
        index: usize,
    },
}

impl Emission {
    /// Absolute top edge of this emission point in printer dots.
    fn position(&self) -> u32 {
        u32::from(match self {
            Self::Band(band) => band.top,
            Self::Control { y, .. } => *y,
        })
    }

    /// Sort key: position first, document order second.
    fn key(&self) -> (u16, usize) {
        match self {
            Self::Band(band) => (band.top, band.index),
            Self::Control { y, index } => (*y, *index),
        }
    }
}

/// Content leaves whose vertical intervals strictly overlap.
struct Band {
    /// Absolute top edge in printer dots.
    top: u16,
    /// Current bottom edge in printer dots, used while the band grows.
    bottom: u32,
    /// Smallest layout index among the members. Always a member.
    index: usize,
    /// Layout indices of the members, ascending by y, then document order.
    members: Vec<usize>,
}

impl Band {
    /// Starts a band at `placed`.
    fn start(placed: &PlacedLeaf<'_>, index: usize) -> Self {
        Self {
            top: placed.y,
            bottom: u32::from(placed.y) + u32::from(placed.height),
            index,
            members: alloc::vec![index],
        }
    }

    /// Absorbs a leaf whose interval overlaps this band.
    fn grow(&mut self, placed: &PlacedLeaf<'_>, index: usize) {
        self.bottom = self
            .bottom
            .max(u32::from(placed.y) + u32::from(placed.height));
        self.index = self.index.min(index);
        self.members.push(index);
    }
}

/// Printer state tracked between bands.
///
/// Values start at the defaults set by [`Op::Init`]. Text bands never emit
/// [`Op::Align`] because runs and gaps place the text. The code page starts
/// unknown because the power-on page is not trusted.
struct State {
    /// Bold is active.
    bold: bool,
    /// Underline is active.
    underline: bool,
    /// White-on-black is active.
    invert: bool,
    /// Character magnification.
    size: [u8; 2],
    /// Selected font.
    font: Font,
    /// Selected line justification.
    align: TextAlign,
    /// Selected code page slot. `None` until one is set.
    page: Option<u8>,
    /// Custom line advance. `None` means the printer default.
    advance: Option<u8>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            bold: false,
            underline: false,
            invert: false,
            size: [1, 1],
            font: Font::A,
            align: TextAlign::Left,
            page: None,
            advance: None,
        }
    }
}

/// One printed line within a band row.
struct Run {
    /// First normal cell the run occupies.
    column: u32,
    /// Number of normal cells the run covers.
    cells: u32,
    /// Text to print.
    text: String,
    /// Text style of the run.
    style: TextStyle,
}

/// Lowers `document` to the operations `profile` executes.
///
/// Every position and size comes from [`layout`]. Each band becomes the ops
/// that print it, and gaps between bands become [`Op::FeedDots`] moves. The
/// document is validated first, because documents built in code bypass the
/// checks [`Document::from_json`] performs.
///
/// # Errors
///
/// Returns [`Error::Invalid`] or [`Error::Schema`] when validation fails.
/// Returns [`Error::Unsupported`] when the mode is [`RenderMode::Raster`],
/// when the profile is not ESC/POS, when its dpi is outside 1 to 255, the
/// range of [`Op::MotionUnits`], or when a band cannot be printed with the
/// native commands. Examples are mixed fonts or sizes, a line wider than the
/// grid, overlapping text, unencodable text, text with a character that is
/// not one cell wide (such as a combining mark, a soft hyphen or a wide
/// character), an image (images need raster output, which is not
/// implemented), Hebrew, Arabic or Thai text (these scripts need shaping,
/// which joins and reorders letters), and a QR code or barcode that the
/// profile cannot print.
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

    let mut ops = alloc::vec![
        Op::Init,
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        Op::MotionUnits {
            horizontal: dpi,
            vertical: dpi,
        },
    ];

    let laid = layout::layout(document, profile);
    let mut cursor = 0_u32;
    let mut state = State::default();
    for emission in collect_emissions(&laid.leaves) {
        let position = emission.position();
        if position > cursor {
            feed_dots(&mut ops, position - cursor);
        }
        match emission {
            Emission::Band(band) => {
                let advance = emit_band(&mut ops, &laid, &band, profile, &mut state)?;
                // A band starts at the later of its top edge and the cursor.
                // Rounding a line to the next row can print past the band's
                // bottom edge, so the next band starts from the cursor instead
                // of moving the paper backwards.
                cursor = advance_cursor(cursor, band.top, advance);
            }
            Emission::Control { y, index } => {
                match laid.leaves[index].node {
                    Node::Feed(feed) => {
                        if feed.lines > 0 {
                            restore_spacing(&mut ops, &mut state);
                            ops.push(Op::FeedLines(feed.lines));
                        }
                    }
                    Node::Cut(node) => {
                        restore_spacing(&mut ops, &mut state);
                        cut(&mut ops, node.mode.unwrap_or(CutMode::Partial), profile);
                    }
                    Node::Drawer(drawer) => {
                        if profile.caps.pulse_standard {
                            ops.push(Op::Drawer {
                                pin: drawer.pin.unwrap_or(2),
                                on_ms: 100,
                                off_ms: 500,
                            });
                        }
                    }
                    _ => unreachable!("controls are the only leaves outside a band"),
                }
                cursor = advance_cursor(cursor, y, 0);
            }
        }
    }

    restore_spacing(&mut ops, &mut state);
    Ok(ops)
}

/// Encodes `document` as printer bytes for `profile`.
///
/// Lowers the document with [`to_ops`] and serializes the operations with the
/// profile's protocol encoder.
///
/// # Errors
///
/// Returns the same errors as [`to_ops`].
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
///     r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
/// )?;
/// let bytes = slipkit_core::encode(&document, &profile, slipkit_core::RenderMode::Auto)?;
/// assert!(bytes.starts_with(b"\x1B@"));
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn encode(document: &Document, profile: &Profile, mode: RenderMode) -> Result<Vec<u8>, Error> {
    let ops = to_ops(document, profile, mode)?;
    crate::protocol::escpos::encode(&ops, profile)
}

/// Collects bands and controls in emission order. Spacers take no part.
///
/// A band is a connected component of strictly overlapping vertical intervals
/// over content leaves. Intervals that only touch stay in separate bands, and
/// controls never join one.
fn collect_emissions(leaves: &[PlacedLeaf<'_>]) -> Vec<Emission> {
    let mut content: Vec<usize> = leaves
        .iter()
        .enumerate()
        .filter(|(_, placed)| {
            matches!(
                placed.node,
                Node::Text(_) | Node::Divider(_) | Node::Image(_) | Node::Qr(_) | Node::Barcode(_)
            )
        })
        .map(|(index, _)| index)
        .collect();
    content.sort_unstable_by_key(|&index| (leaves[index].y, index));

    let mut emissions = Vec::new();
    let mut open: Option<Band> = None;
    for index in content {
        let placed = &leaves[index];
        let top = u32::from(placed.y);
        if let Some(band) = open.as_mut()
            && placed.height > 0
            && top < band.bottom
        {
            band.grow(placed, index);
        } else {
            if let Some(band) = open.take() {
                emissions.push(Emission::Band(band));
            }
            open = Some(Band::start(placed, index));
        }
    }
    if let Some(band) = open {
        emissions.push(Emission::Band(band));
    }

    for (index, placed) in leaves.iter().enumerate() {
        if matches!(placed.node, Node::Feed(_) | Node::Cut(_) | Node::Drawer(_)) {
            emissions.push(Emission::Control { y: placed.y, index });
        }
    }

    emissions.sort_unstable_by_key(Emission::key);
    emissions
}

/// Emits one content band and returns the vertical advance it printed, in dots.
///
/// A band holds either text and dividers or exactly one native code. The
/// printer cannot mix the two, nor print an image natively, so those bands
/// fail with [`Error::Unsupported`].
fn emit_band(
    ops: &mut Vec<Op>,
    laid: &layout::Layout<'_>,
    band: &Band,
    profile: &Profile,
    state: &mut State,
) -> Result<u32, Error> {
    let mut code = None;
    let mut has_text = false;
    for &index in &band.members {
        match laid.leaves[index].node {
            Node::Text(_) | Node::Divider(_) => has_text = true,
            Node::Qr(_) | Node::Barcode(_) => {
                if code.replace(index).is_some() {
                    return Err(unsupported("a line contains more than one code"));
                }
            }
            Node::Image(_) => return Err(unsupported("an image needs raster output")),
            _ => unreachable!("bands hold content leaves only"),
        }
    }
    if let Some(index) = code {
        if has_text {
            return Err(unsupported("a line mixes text with another node kind"));
        }
        return emit_code_band(ops, laid, index, profile, state);
    }
    emit_text_band(ops, laid, band, profile, state)
}

/// Emits one text band and returns the vertical advance it printed, in dots.
///
/// Every line is placed by snapping the layout box onto the printer's cell
/// grid. The printer cannot honor a line outside its box or the print grid,
/// nor two lines in one cell, so those cases fail with [`Error::Unsupported`].
fn emit_text_band(
    ops: &mut Vec<Op>,
    laid: &layout::Layout<'_>,
    band: &Band,
    profile: &Profile,
    state: &mut State,
) -> Result<u32, Error> {
    // Bands start from one content leaf and only grow, so `index` is always a
    // member and there is always at least one member to read the style from.
    let first = band.index;

    let font = laid.leaves[first].style.font;
    let size = laid.leaves[first].style.size;
    for &index in &band.members {
        let style = laid.leaves[index].style;
        if style.font != font || style.size != size {
            return Err(unsupported("a line mixes fonts or character sizes"));
        }
    }

    let cell = profile.cell(font);
    let char_width = u32::from(cell.width) * u32::from(size[0]);
    let advance = profile.line_advance(font, size[1]);
    let advance_byte =
        u8::try_from(advance).map_err(|_| unsupported("line advance exceeds 255 motion units"))?;
    let advance_dots = u32::from(advance);

    // Complex scripts may encode in the printer's pages but print unjoined or
    // in the wrong order, so they are rejected before a page is chosen.
    let mut fills: Vec<String> = Vec::new();
    for &index in &band.members {
        match laid.leaves[index].node {
            Node::Text(_) => {
                for line in &laid.leaves[index].lines {
                    if line.chars().any(is_complex_script) {
                        return Err(unsupported(COMPLEX_SCRIPT));
                    }
                }
            }
            Node::Divider(divider) => {
                let fill = divider.fill.unwrap_or('-');
                if is_complex_script(fill) {
                    return Err(unsupported(COMPLEX_SCRIPT));
                }
                let mut text = String::new();
                text.push(fill);
                fills.push(text);
            }
            _ => unreachable!("text bands hold text and dividers only"),
        }
    }

    // The printer advances one cell per byte, so a natively printed line must
    // be one cell per character. Anything else would print at the wrong
    // position or as a substitute glyph.
    let not_one_cell = |text: &str| {
        text.chars()
            .any(|character| UnicodeWidthChar::width(character) != Some(1))
    };
    for &index in &band.members {
        if let Node::Text(_) = laid.leaves[index].node
            && laid.leaves[index]
                .lines
                .iter()
                .any(|line| not_one_cell(line))
        {
            return Err(unsupported(NOT_ONE_CELL));
        }
    }
    if fills.iter().any(|fill| not_one_cell(fill)) {
        return Err(unsupported(NOT_ONE_CELL));
    }

    let cell_width = u32::from(cell.width);
    let grid_cells = u32::from(laid.width) / cell_width;
    let mut rows: BTreeMap<u32, Vec<Run>> = BTreeMap::new();
    for &index in &band.members {
        let placed = &laid.leaves[index];
        let first_row = snap(u32::from(placed.y) - u32::from(band.top), advance_dots);
        match placed.node {
            Node::Text(_) => {
                for (offset, line) in placed.lines.iter().enumerate() {
                    let row = first_row + u32::try_from(offset).unwrap_or(u32::MAX);
                    let runs = rows.entry(row).or_default();
                    if line.is_empty() {
                        continue;
                    }
                    let line_cells =
                        u32::try_from(display_width(line)).unwrap_or(u32::MAX) * u32::from(size[0]);
                    let box_cells = (u32::from(placed.width) / cell_width).max(1);
                    if line_cells > box_cells {
                        return Err(unsupported("a text line is wider than its box"));
                    }
                    let inset = match placed.style.align {
                        TextAlign::Left => 0,
                        TextAlign::Center => (box_cells - line_cells) / 2,
                        TextAlign::Right => box_cells.saturating_sub(line_cells),
                    };
                    let column = snap(u32::from(placed.x), cell_width) + inset;
                    if column > grid_cells || column + line_cells > grid_cells {
                        return Err(unsupported("a text line is wider than the print grid"));
                    }
                    runs.push(Run {
                        column,
                        cells: line_cells,
                        text: line.clone(),
                        style: placed.style,
                    });
                }
            }
            Node::Divider(divider) => {
                let runs = rows.entry(first_row).or_default();
                let column = snap(u32::from(placed.x), cell_width);
                let count = (u32::from(placed.width) / char_width)
                    .min(grid_cells.saturating_sub(column) / u32::from(size[0]));
                if count > 0 {
                    let text: String = core::iter::repeat_n(
                        divider.fill.unwrap_or('-'),
                        usize::try_from(count).unwrap_or(usize::MAX),
                    )
                    .collect();
                    runs.push(Run {
                        column,
                        cells: count * u32::from(size[0]),
                        text,
                        style: placed.style,
                    });
                }
            }
            _ => unreachable!("text bands hold text and dividers only"),
        }
    }

    for runs in rows.values_mut() {
        runs.sort_unstable_by_key(|run| run.column);
        let mut end = 0_u32;
        for run in runs.iter() {
            if run.column < end {
                return Err(unsupported("text overlaps after snapping to the cell grid"));
            }
            end = run.column + run.cells;
        }
    }

    let mut texts: Vec<&str> = Vec::new();
    for &index in &band.members {
        if matches!(laid.leaves[index].node, Node::Text(_)) {
            texts.extend(laid.leaves[index].lines.iter().map(String::as_str));
        }
    }
    texts.extend(fills.iter().map(String::as_str));
    let Some(page) = codepage::choose(profile, &texts) else {
        return Err(unsupported(
            "text cannot be encoded in any code page of this printer",
        ));
    };

    if state.font != font {
        ops.push(Op::Font(font));
        state.font = font;
        state.page = None;
    }
    if state.page != Some(page) {
        ops.push(Op::CodePage(page));
        state.page = Some(page);
    }
    if state.advance != Some(advance_byte) {
        ops.push(Op::LineSpacing(advance_byte));
        state.advance = Some(advance_byte);
    }

    let row_count = rows.keys().next_back().map_or(0, |&row| row + 1);
    for row in 0..row_count {
        if let Some(runs) = rows.remove(&row) {
            emit_row(ops, state, runs);
        }
        ops.push(Op::LineFeed);
    }
    Ok(row_count * advance_dots)
}

/// Emits one native code band and returns the drawn height in dots.
///
/// The symbol replaces the line, so the cursor advances by the box height and
/// no line feed follows. Alignment comes from the placed box because the
/// printer only knows left, center and right.
fn emit_code_band(
    ops: &mut Vec<Op>,
    laid: &layout::Layout<'_>,
    index: usize,
    profile: &Profile,
    state: &mut State,
) -> Result<u32, Error> {
    let placed = &laid.leaves[index];
    let op = match placed.node {
        Node::Qr(qr) => {
            if !profile.caps.qr {
                return Err(unsupported("a QR code needs raster output on this printer"));
            }
            Op::Qr {
                data: qr.data.clone(),
                module: qr.module.unwrap_or(6),
                ecc: qr.ecc.unwrap_or(Ecc::M),
            }
        }
        Node::Barcode(barcode) => {
            if !profile.caps.barcode_b {
                return Err(unsupported("a barcode needs raster output on this printer"));
            }
            // `to_ops` validates the height to 1 to 255 first, so this
            // conversion cannot fail. `map_err` keeps it total without a panic.
            let height = u8::try_from(barcode.height.unwrap_or(80))
                .map_err(|_| unsupported("barcode height is outside 1 to 255"))?;
            Op::Barcode {
                kind: barcode.kind,
                data: barcode.data.clone(),
                height,
                hri: barcode.hri.unwrap_or(Hri::Below),
            }
        }
        _ => unreachable!("code bands hold one code leaf"),
    };

    let tolerance = u32::from(profile.cell(Font::A).width) / 2;
    let align = code_alignment(placed, laid.width, tolerance)?;

    reset_style(ops, state);
    if state.align != align {
        ops.push(Op::Align(align));
        state.align = align;
    }
    ops.push(op);
    if state.align != TextAlign::Left {
        ops.push(Op::Align(TextAlign::Left));
        state.align = TextAlign::Left;
    }
    Ok(u32::from(placed.height))
}

/// Error message for a code box the print grid cannot classify.
const CODE_ALIGNMENT: &str = "a code is not left-, centered or right-aligned on the print grid";

/// Classifies a code box as left, center or right on the native grid.
///
/// The nearest keyword within `tolerance` wins, ties keeping the
/// left/center/right order. A box wider than the grid, or one no keyword fits,
/// is unsupported.
fn code_alignment(placed: &PlacedLeaf<'_>, grid: u16, tolerance: u32) -> Result<TextAlign, Error> {
    let width = u32::from(placed.width);
    let grid = u32::from(grid);
    if width > grid {
        return Err(unsupported(CODE_ALIGNMENT));
    }
    let x = u32::from(placed.x);
    let mut best: Option<(u32, TextAlign)> = None;
    for (distance, align) in [
        (x, TextAlign::Left),
        (((grid - width) / 2).abs_diff(x), TextAlign::Center),
    ] {
        if distance <= tolerance && best.is_none_or(|(nearest, _)| distance < nearest) {
            best = Some((distance, align));
        }
    }
    if let Some(distance) = grid.checked_sub(x.saturating_add(width))
        && distance <= tolerance
        && best.is_none_or(|(nearest, _)| distance < nearest)
    {
        best = Some((distance, TextAlign::Right));
    }
    best.map(|(_, align)| align)
        .ok_or_else(|| unsupported(CODE_ALIGNMENT))
}

/// Turns off bold, underline and inverted text.
fn clear_styles(ops: &mut Vec<Op>, state: &mut State) {
    if state.bold {
        ops.push(Op::Bold(false));
        state.bold = false;
    }
    if state.underline {
        ops.push(Op::Underline(false));
        state.underline = false;
    }
    if state.invert {
        ops.push(Op::Invert(false));
        state.invert = false;
    }
}

/// Resets size and run styles so a code draws at its deterministic extent.
fn reset_style(ops: &mut Vec<Op>, state: &mut State) {
    clear_styles(ops, state);
    if state.size != [1, 1] {
        ops.push(Op::Size {
            width: 1,
            height: 1,
        });
        state.size = [1, 1];
    }
}

/// Emits one row: padding gaps with unstyled spaces and runs with their style.
fn emit_row(ops: &mut Vec<Op>, state: &mut State, runs: Vec<Run>) {
    let mut cursor = 0_u32;
    for run in runs {
        let end = run.column + run.cells;
        if run.column > cursor {
            emit_padding(ops, state, run.column - cursor, run.style.size[1]);
        }
        emit_run(ops, state, run);
        cursor = end;
    }
}

/// Emits unstyled single-width spaces filling `cells` normal cells.
fn emit_padding(ops: &mut Vec<Op>, state: &mut State, cells: u32, height: u8) {
    clear_styles(ops, state);
    let size = [1, height];
    if state.size != size {
        ops.push(Op::Size {
            width: size[0],
            height: size[1],
        });
        state.size = size;
    }
    let spaces = " ".repeat(usize::try_from(cells).unwrap_or(usize::MAX));
    ops.push(Op::Text(spaces));
}

/// Emits one run after applying its size and style differences.
fn emit_run(ops: &mut Vec<Op>, state: &mut State, run: Run) {
    let style = run.style;
    if state.size != style.size {
        ops.push(Op::Size {
            width: style.size[0],
            height: style.size[1],
        });
        state.size = style.size;
    }
    if state.bold != style.bold {
        ops.push(Op::Bold(style.bold));
        state.bold = style.bold;
    }
    if state.underline != style.underline {
        ops.push(Op::Underline(style.underline));
        state.underline = style.underline;
    }
    if state.invert != style.invert {
        ops.push(Op::Invert(style.invert));
        state.invert = style.invert;
    }
    ops.push(Op::Text(run.text));
}

/// Restores the default line advance if a custom one is active.
fn restore_spacing(ops: &mut Vec<Op>, state: &mut State) {
    if state.advance.take().is_some() {
        ops.push(Op::LineSpacingDefault);
    }
}

/// Whether `character` belongs to a script that needs shaped raster output.
fn is_complex_script(character: char) -> bool {
    matches!(
        u32::from(character),
        0x0590..=0x05FF
            | 0xFB1D..=0xFB4F
            | 0x0600..=0x06FF
            | 0x0750..=0x077F
            | 0x08A0..=0x08FF
            | 0xFB50..=0xFDFF
            | 0xFE70..=0xFEFF
            | 0x0E00..=0x0E7F
    )
}

/// Error message for text in a script that needs shaped output.
const COMPLEX_SCRIPT: &str = "Hebrew, Arabic and Thai text needs shaped raster output";

/// Error message for text the native one-cell character model cannot print.
const NOT_ONE_CELL: &str = "text has characters that are not one cell wide";

/// Integer round-half-up: `(value + unit / 2) / unit`.
fn snap(value: u32, unit: u32) -> u32 {
    (value + unit / 2) / unit
}

/// Moves the cursor after printing at `top`, never backwards.
///
/// Rounding a line to the next row can print past the band's bottom edge, so
/// the next band's top edge may sit above the cursor. The band starts at the
/// cursor and adds its printed height.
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

#[cfg(test)]
mod tests {
    use super::{advance_cursor, snap};

    #[test]
    fn half_row_offsets_round_up() {
        assert_eq!(snap(15, 30), 1);
        assert_eq!(snap(14, 30), 0);
        assert_eq!(snap(45, 30), 2);
    }

    #[test]
    fn a_half_row_overrun_advances_from_the_cursor() {
        // Rounding a line to the next row can leave a band's top half a row
        // above the cursor. The next band then prints from the cursor.
        assert_eq!(advance_cursor(60, 45, 30), 90);
        // A control never adds height, so it only keeps the cursor in place.
        assert_eq!(advance_cursor(60, 45, 0), 60);
    }
}
