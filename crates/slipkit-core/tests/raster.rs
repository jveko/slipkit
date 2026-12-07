//! Raster lowering through a recording rasterizer.
#![cfg(feature = "builtin-profiles")]

use core::cell::{Cell, RefCell};

use proptest::prelude::*;
use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle, display_width};
use slipkit_core::model::{
    Barcode, BarcodeKind, Container, Cut, CutMode, Dither, Divider, Drawer, Ecc, Feed, Font, Hri,
    Image, Justify, Length, Qr, Spacer, Style, Text, TextAlign,
};
use slipkit_core::profile::{
    self, Capabilities, CodePageSlot, Media, MediaKind, PrinterFont, Profile, Protocol,
};
use slipkit_core::protocol::escpos;
use slipkit_core::protocol::{Bitmap, Op};
use slipkit_core::raster::{BandImage, BandPart, RasterError, Rasterize, TextMode};
use slipkit_core::{Document, Error, Node, Options, RenderMode, to_ops, to_ops_with};

/// A 100x50 PNG.
const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAANUlEQVR42u3WsQ0AMAgEsd9/abIANSLIt4DbSw0UCASyDkkTBAKBQCCQ/xFLBIFAIBDIIeQBbG/nCBAJGWAAAAAASUVORK5CYII=";

fn tm_t20iii() -> Profile {
    profile::by_id("TM-T20III").unwrap()
}

fn tm_p80() -> Profile {
    profile::by_id("TM-P80").unwrap()
}

/// A StarPRNT profile with the capabilities the fallbacks need.
fn star_profile() -> Profile {
    Profile {
        protocol: Protocol::StarPrnt,
        ..bare(
            &[(0, "Normal"), (1, "CP437")],
            Capabilities {
                qr: true,
                barcode_b: true,
                bit_image_raster: true,
                max_magnification: 6,
                max_qr_version: 40,
                ..Capabilities::default()
            },
        )
    }
}

fn document(json: &str) -> Document {
    Document::from_json(json).unwrap()
}

/// A bare ESC/POS profile with the given code pages and capabilities.
fn bare(pages: &[(u8, &str)], caps: Capabilities) -> Profile {
    Profile {
        id: "test".into(),
        name: "test".into(),
        vendor: "test".into(),
        notes: String::new(),
        aliases: Vec::new(),
        protocol: Protocol::EscPos,
        media: Media {
            kind: MediaKind::Roll,
            dpi: Some(203),
            width_mm: None,
            width_dots: Some(576),
        },
        fonts: Vec::new(),
        code_pages: pages
            .iter()
            .map(|(slot, name)| CodePageSlot {
                slot: *slot,
                name: String::from(*name),
            })
            .collect(),
        caps,
    }
}

fn raster_caps() -> Capabilities {
    Capabilities {
        bit_image_raster: true,
        ..Capabilities::default()
    }
}

/// One recorded band, owned so it outlives the borrowed document strings.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Band {
    width: u16,
    height: u16,
    parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text {
        text: String,
        mode: TextMode,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
        align: TextAlign,
        size: [u8; 2],
        font: Font,
        bold: bool,
    },
    Image {
        data: Vec<u8>,
        dither: Dither,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
    },
    Qr {
        data: String,
        module: u8,
        ecc: Ecc,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
    },
    Barcode {
        kind: BarcodeKind,
        data: String,
        bar_height: u8,
        hri: Hri,
        module: u8,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
    },
}

impl From<&BandImage<'_>> for Band {
    fn from(band: &BandImage<'_>) -> Self {
        Self {
            width: band.width,
            height: band.height,
            parts: band.parts.iter().map(Part::from).collect(),
        }
    }
}

impl From<&BandPart<'_>> for Part {
    fn from(part: &BandPart<'_>) -> Self {
        match *part {
            BandPart::Text {
                text,
                style,
                mode,
                x,
                y,
                width,
                height,
            } => Self::Text {
                text: String::from(text),
                mode,
                x,
                y,
                width,
                height,
                align: style.align,
                size: style.size,
                font: style.font,
                bold: style.bold,
            },
            BandPart::Image {
                data,
                dither,
                x,
                y,
                width,
                height,
            } => Self::Image {
                data: data.to_vec(),
                dither,
                x,
                y,
                width,
                height,
            },
            BandPart::Qr {
                data,
                module,
                ecc,
                x,
                y,
                width,
                height,
            } => Self::Qr {
                data: String::from(data),
                module,
                ecc,
                x,
                y,
                width,
                height,
            },
            BandPart::Barcode {
                kind,
                data,
                bar_height,
                hri,
                module,
                x,
                y,
                width,
                height,
            } => Self::Barcode {
                kind,
                data: String::from(data),
                bar_height,
                hri,
                module,
                x,
                y,
                width,
                height,
            },
            _ => unreachable!("unknown band part"),
        }
    }
}

/// The profile one `draw` call received, owned for comparison.
#[derive(Debug, Clone, PartialEq)]
struct DrawProfile {
    id: String,
    fonts_empty: bool,
    code_pages_empty: bool,
    caps: Capabilities,
    media: Media,
}

impl From<&Profile> for DrawProfile {
    fn from(profile: &Profile) -> Self {
        Self {
            id: profile.id.clone(),
            fonts_empty: profile.fonts.is_empty(),
            code_pages_empty: profile.code_pages.is_empty(),
            caps: profile.caps,
            media: profile.media.clone(),
        }
    }
}

/// A rasterizer that records every band and draws one marker per row.
struct Stub {
    bitmaps: RefCell<Vec<(u16, u16, Vec<u8>)>>,
    profiles: RefCell<Vec<DrawProfile>>,
    bands: RefCell<Vec<Band>>,
    draws: Cell<usize>,
    content: Option<(usize, String)>,
    render: Option<String>,
    wrong_size: bool,
}

impl Stub {
    fn new() -> Self {
        Self {
            bitmaps: RefCell::new(Vec::new()),
            profiles: RefCell::new(Vec::new()),
            bands: RefCell::new(Vec::new()),
            draws: Cell::new(0),
            content: None,
            render: None,
            wrong_size: false,
        }
    }

    fn failing(part: usize, reason: &str) -> Self {
        Self {
            content: Some((part, String::from(reason))),
            ..Self::new()
        }
    }

    fn render_failing(reason: &str) -> Self {
        Self {
            render: Some(String::from(reason)),
            ..Self::new()
        }
    }

    fn wrong_size() -> Self {
        Self {
            wrong_size: true,
            ..Self::new()
        }
    }

    fn bands(&self) -> Vec<Band> {
        self.bands.borrow().clone()
    }

    fn bitmaps(&self) -> Vec<(u16, u16, Vec<u8>)> {
        self.bitmaps.borrow().clone()
    }

    fn profiles(&self) -> Vec<DrawProfile> {
        self.profiles.borrow().clone()
    }

    fn draws(&self) -> usize {
        self.draws.get()
    }
}

impl TextMeasure for Stub {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        _fit: TextFit,
    ) -> MeasuredText {
        let cell = profile.cell(style.font);
        let char_width = u32::from(cell.width) * u32::from(style.size[0]);
        let lines: Vec<String> = text.split('\n').map(String::from).collect();
        let widest = lines
            .iter()
            .map(|line| display_width(line))
            .max()
            .unwrap_or(0);
        let width = (widest as u32 * char_width).min(u32::from(u16::MAX)) as u16;
        let reserve = cell.height + (cell.height / 12).max(1);
        let line_height = u32::from(reserve) * u32::from(style.size[1]);
        MeasuredText {
            width,
            lines,
            line_height: line_height.min(u32::from(u16::MAX)) as u16,
        }
    }
}

impl Rasterize for Stub {
    fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        self.draws.set(self.draws.get() + 1);
        self.profiles.borrow_mut().push(DrawProfile::from(profile));
        self.bands.borrow_mut().push(Band::from(band));
        if let Some((part, reason)) = &self.content {
            return Err(RasterError::Content {
                part: *part,
                reason: reason.clone(),
            });
        }
        if let Some(reason) = &self.render {
            return Err(RasterError::Render(reason.clone()));
        }
        for (index, part) in band.parts.iter().enumerate() {
            if let BandPart::Text {
                text,
                style,
                mode: TextMode::Shaped,
                width,
                ..
            } = part
            {
                let cell = profile.cell(style.font);
                let dots = u32::from(display_width(text) as u16)
                    * u32::from(cell.width)
                    * u32::from(style.size[0]);
                if dots > u32::from(*width) {
                    return Err(RasterError::Content {
                        part: index,
                        reason: format!(
                            "shaped text is {dots} dots wide but its box is {width} dots"
                        ),
                    });
                }
            }
        }
        if self.wrong_size {
            let height = if band.height > 1 {
                band.height - 1
            } else {
                band.height + 1
            };
            return Ok(Bitmap::new(band.width, height).expect("band size"));
        }
        let mut bitmap = Bitmap::new(band.width, band.height).expect("band size");
        for y in 0..band.height {
            bitmap.set(y % band.width, y, true);
        }
        self.bitmaps
            .borrow_mut()
            .push((band.width, band.height, bitmap.data().to_vec()));
        Ok(bitmap)
    }
}

/// Lowers `json` in raster mode and returns the ops, recorded bands and draws.
fn raster_ops(json: &str, profile: &Profile) -> (Vec<Op>, Vec<Band>, usize) {
    let document = document(json);
    let stub = Stub::new();
    let ops = to_ops_with(
        &document,
        profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();
    (ops, stub.bands(), stub.draws())
}

fn rasters(ops: &[Op]) -> Vec<&Bitmap> {
    ops.iter()
        .filter_map(|op| match op {
            Op::Raster(bitmap) => Some(bitmap),
            _ => None,
        })
        .collect()
}

fn error_of(json: &str, profile: &Profile) -> Error {
    let document = document(json);
    to_ops_with(
        &document,
        profile,
        &Options::default().mode(RenderMode::Raster),
        &Stub::new(),
    )
    .unwrap_err()
}

/// Returns the reason of an unsupported or render error.
fn error_reason(error: &Error) -> &str {
    match error {
        Error::Unsupported { reason, .. } | Error::Render { reason, .. } => reason,
        other => panic!("expected an unsupported or render error, got {other:?}"),
    }
}

#[test]
fn raster_mode_draws_every_content_band() {
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"text","content":"Hi"}},
            {{"type":"divider","char":"="}},
            {{"type":"image","data":"{LOGO}"}},
            {{"type":"qr","data":"hi"}},
            {{"type":"barcode","kind":"code128","data":"ABC"}}
        ]}}}}"#
    );
    let (ops, bands, draws) = raster_ops(&json, &tm_t20iii());

    assert_eq!(draws, 5, "one drawing pass per content band");
    assert_eq!(bands.len(), 5);
    assert!(bands.iter().all(|band| !band.parts.is_empty()));
    assert!(
        ops.iter().all(|op| !matches!(
            op,
            Op::Text(_) | Op::CodePage(_) | Op::Qr { .. } | Op::Barcode { .. }
        )),
        "raster mode emits no text or native code ops: {ops:?}"
    );
    assert!(!rasters(&ops).is_empty());
}

#[test]
fn raster_mode_draws_on_the_media_only_profile() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let document = document(json);
    let stub = Stub::new();
    let target = tm_t20iii();
    to_ops_with(
        &document,
        &target,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();

    let profiles = stub.profiles();
    assert_eq!(profiles.len(), 1);
    assert_eq!(
        profiles[0],
        DrawProfile {
            id: String::new(),
            fonts_empty: true,
            code_pages_empty: true,
            caps: Capabilities::default(),
            media: target.media.clone(),
        }
    );
}

#[test]
fn a_band_taller_than_forty_eight_rows_is_chunked() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"a\nb\nc\nd\ne"}}"#;
    let (ops, bands, _) = raster_ops(json, &tm_t20iii());

    assert_eq!(bands.len(), 1);
    assert_eq!(bands[0].height, 160);
    assert_eq!(bands[0].width, 16);
    let chunks = rasters(&ops);
    let heights: Vec<u16> = chunks.iter().map(|bitmap| bitmap.height()).collect();
    assert_eq!(heights, [48, 48, 48, 16]);
    assert!(
        ops[4..8].iter().all(|op| matches!(op, Op::Raster(_))),
        "chunks abut with no other op between them: {ops:?}"
    );
    assert_eq!(ops[8], Op::FeedDots(10), "the last stride is fed");
}

#[test]
fn raster_chunks_carry_the_drawn_rows_in_order() {
    // A 64-dot wide, 160-row band: 48 is not a multiple of the width, so a
    // chunk sliced from row 0 cannot equal the rows it replaces.
    let json =
        r#"{"schema":1,"root":{"type":"text","content":"abcde\nabcde\nabcde\nabcde\nabcde"}}"#;
    let document = document(json);
    let stub = Stub::new();
    let ops = to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();

    let drawn = stub.bitmaps();
    assert_eq!(drawn.len(), 1);
    let (width, height, data) = &drawn[0];
    assert_eq!((*width, *height), (64, 160));

    let chunks = rasters(&ops);
    assert_eq!(chunks.len(), 4);
    let mut joined = Vec::new();
    for chunk in &chunks {
        joined.extend_from_slice(chunk.data());
    }
    assert_eq!(&joined, data, "each chunk carries its own rows");
}

#[test]
fn the_canvas_width_is_the_ink_extent_rounded_to_eight() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"abcde"}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());

    assert_eq!(bands[0].width, 64);
    assert_eq!(
        bands[0].parts.first(),
        Some(&Part::Text {
            text: String::from("abcde"),
            mode: TextMode::Cell,
            x: 0,
            y: 0,
            width: 60,
            height: 24,
            align: TextAlign::Left,
            size: [1, 1],
            font: Font::A,
            bold: false,
        })
    );
}

#[test]
fn the_canvas_width_rounds_ink_up_past_the_paper_edge() {
    // A 590-dot paper gives a 588-dot grid, so the ink extent rounds up to
    // 592. The last byte extends two blank columns past the paper edge, which
    // the printer does not print.
    let mut profile = bare(&[(0, "CP437")], raster_caps());
    profile.media.width_dots = Some(590);
    let json = r#"{"schema":1,"root":{"type":"text","content":"X","style":{"align":"right"}}}"#;
    let (_, bands, _) = raster_ops(json, &profile);

    assert_eq!(bands[0].width, 592);
    match &bands[0].parts[0] {
        Part::Text { x, width, .. } => {
            assert_eq!((*x, *width), (576, 12));
        }
        other => panic!("expected a text part, got {other:?}"),
    }
}

#[test]
fn raster_mode_keeps_the_canonical_cells_on_forty_two_columns() {
    let json =
        r#"{"schema":1,"root":{"type":"text","content":"e\u0301","style":{"align":"right"}}}"#;
    for id in ["TM-T20II-42col", "TM-P80-42col"] {
        let (_, bands, _) = raster_ops(json, &profile::by_id(id).unwrap());

        assert_eq!(bands[0].width, 544, "{id}");
        match &bands[0].parts[0] {
            Part::Text { x, width, .. } => assert_eq!((*x, *width), (528, 12), "{id}"),
            other => panic!("expected a text part, got {other:?}"),
        }
    }
}

#[test]
fn the_canvas_height_is_the_part_bottom() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"a\nb"}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());

    assert_eq!(bands[0].height, 58);
    assert_eq!(bands[0].parts.len(), 2);
}

#[test]
fn a_blank_middle_line_keeps_the_stride_between_parts() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"a\n\nb"}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());

    let ys: Vec<u16> = bands[0]
        .parts
        .iter()
        .map(|part| match part {
            Part::Text { y, .. } => *y,
            other => panic!("expected a text part, got {other:?}"),
        })
        .collect();
    assert_eq!(ys, [0, 68]);
    assert_eq!(bands[0].height, 92);
}

#[test]
fn a_band_too_tall_to_draw_is_a_render_error() {
    // 1928 lines at a 34-dot stride make the band 65,552 dots tall, past the
    // largest bitmap a band can hold.
    let content = "a\\n".repeat(1927) + "a";
    let json = format!(r#"{{"schema":1,"root":{{"type":"text","content":"{content}"}}}}"#);
    let error = error_of(&json, &tm_t20iii());
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "the page is too tall to draw");
}

#[test]
fn a_narrow_no_break_space_keeps_its_character() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"A\u202FB"}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());
    match bands[0].parts[0] {
        Part::Text { ref text, .. } => assert_eq!(text, "A\u{202F}B"),
        ref other => panic!("expected a text part, got {other:?}"),
    }
}

#[test]
fn a_divider_is_cell_text_of_the_fill_character() {
    let json = r#"{"schema":1,"root":{"type":"divider","char":"="}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());

    assert_eq!(
        bands[0].parts[0],
        Part::Text {
            text: "=".repeat(48),
            mode: TextMode::Cell,
            x: 0,
            y: 0,
            width: 576,
            height: 24,
            align: TextAlign::Left,
            size: [1, 1],
            font: Font::A,
            bold: false,
        }
    );
}

#[test]
fn a_wide_divider_fill_is_measured_at_its_display_width() {
    let json = r#"{"schema":1,"root":{"type":"divider","char":"漢","style":{"width":300}}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());

    assert_eq!(
        bands[0].parts[0],
        Part::Text {
            text: "漢".repeat(12),
            mode: TextMode::Cell,
            x: 0,
            y: 0,
            width: 288,
            height: 24,
            align: TextAlign::Left,
            size: [1, 1],
            font: Font::A,
            bold: false,
        }
    );
    assert_eq!(bands[0].width, 288);
}

fn geometry_order_error(image_first: bool) -> Error {
    let image = r#"{"type":"image","data":"AA=="}"#;
    let text = r#"{"type":"text","content":"xxxxxxxxxxxxxxxxxxxx","style":{"width":"12ch","wrap":false,"flex_shrink":0}}"#;
    let children = if image_first {
        format!("{image},{text}")
    } else {
        format!("{text},{image}")
    };
    let json = format!(r#"{{"schema":1,"root":{{"type":"row","children":[{children}]}}}}"#);
    error_of(&json, &tm_t20iii())
}

#[test]
fn a_fatal_text_error_wins_over_an_image_probe_error_in_either_order() {
    for image_first in [true, false] {
        match geometry_order_error(image_first) {
            Error::Unsupported {
                reason: message, ..
            } => {
                assert_eq!(message, "a text line is wider than its box");
            }
            other => panic!("expected the fatal text error, got {other:?}"),
        }
    }
}

#[test]
fn a_profile_without_raster_graphics_is_unsupported() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let profile = bare(&[(0, "CP437")], Capabilities::default());
    match error_of(json, &profile) {
        Error::Unsupported {
            reason: message, ..
        } => assert_eq!(message, "no raster graphics on test"),
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn a_profile_without_raster_graphics_wins_over_a_code_width_error() {
    // The 15-character code is 600 dots wide on a 576-dot paper. The
    // capability gate runs before the code width pre-pass, so it reports the
    // missing raster mode.
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128",
        "data":"ABCDEFGHIJKLMNO"}}"#;
    let profile = bare(&[(0, "CP437")], Capabilities::default());
    match error_of(json, &profile) {
        Error::Unsupported {
            reason: message, ..
        } => assert_eq!(message, "no raster graphics on test"),
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn a_star_profile_prints_raster_bands() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let (ops, bands, draws) = raster_ops(json, &star_profile());
    assert_eq!(draws, 1);
    assert_eq!(bands.len(), 1);
    assert_eq!(rasters(&ops).len(), 1);
}

#[test]
fn star_raster_chunks_stay_under_the_sm_l_row_limit() {
    // The SM-L series rejects raster rows above 3200 dots. Lowering chunks
    // every band into 48-row images, so a band taller than the limit still
    // produces commands the printer accepts.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"{}"}}}}"#,
        ["Hi"; 200].join("\\n")
    );
    let (ops, bands, _) = raster_ops(&json, &star_profile());
    assert_eq!(bands.len(), 1);
    assert!(
        bands[0].height > 3200,
        "the band exceeds the printer row limit: {}",
        bands[0].height
    );
    let heights = rasters(&ops)
        .iter()
        .map(|bitmap| u32::from(bitmap.height()))
        .collect::<Vec<_>>();
    assert!(
        heights.iter().all(|&height| height <= 48),
        "every chunk stays within 48 rows: {heights:?}"
    );
    assert!(
        heights.iter().sum::<u32>() > 3200,
        "the chunks cover the tall band: {heights:?}"
    );
}

#[test]
fn a_dpi_outside_motion_units_is_unsupported() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let mut profile = bare(&[(0, "CP437")], raster_caps());
    profile.media.dpi = Some(300);
    match error_of(json, &profile) {
        Error::Unsupported {
            reason: message, ..
        } => {
            assert_eq!(message, "printer dpi does not fit the motion-unit command");
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }
}

#[test]
fn a_partial_cut_and_a_drawer_survive_raster_mode() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},
        {"type":"cut","mode":"partial"},
        {"type":"drawer","pin":5}
    ]}}"#;
    let (ops, _, _) = raster_ops(json, &tm_t20iii());

    assert!(ops.contains(&Op::Cut(CutMode::Partial)));
    assert!(ops.contains(&Op::Drawer {
        pin: 5,
        on_ms: 100,
        off_ms: 500,
    }));
}

#[test]
fn a_full_cut_becomes_partial_without_full_cut_support() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},
        {"type":"cut","mode":"full"}
    ]}}"#;
    let generic = profile::by_id("generic-80mm").unwrap();
    let (ops, _, _) = raster_ops(json, &generic);

    assert!(ops.contains(&Op::Cut(CutMode::Partial)));
    assert!(!ops.contains(&Op::Cut(CutMode::Full)));
}

#[test]
fn a_content_error_names_the_text_field() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let document = document(json);
    let stub = Stub::failing(0, "no loaded font has a glyph for 'H'");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.content");
            assert_eq!(reason, "no loaded font has a glyph for 'H'");
        }
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn a_content_error_names_the_data_field_of_an_image() {
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"image","data":"{LOGO}"}},
            {{"type":"text","content":"Hi"}}
        ]}}}}"#
    );
    let document = document(&json);
    let stub = Stub::failing(0, "image data is not a PNG or JPEG");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.children[0].data");
            assert_eq!(reason, "image data is not a PNG or JPEG");
        }
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn a_content_error_names_the_second_part_of_a_band() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"Hi"},
        {"type":"qr","data":"hi"}
    ]}}"#;
    let document = document(json);
    let stub = Stub::failing(1, "no module fits");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.children[1].data");
            assert_eq!(reason, "no module fits");
        }
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn a_content_error_names_the_char_field_of_a_divider() {
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"Hi"},
        {"type":"divider","char":"="}
    ]}}"#;
    let document = document(json);
    let stub = Stub::failing(1, "no glyph for '-'");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Invalid { path, reason }) => {
            assert_eq!(path, "root.children[1].char");
            assert_eq!(reason, "no glyph for '-'");
        }
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn a_content_error_names_the_data_field_of_a_qr_code() {
    let json = r#"{"schema":1,"root":{"type":"qr","data":"hi"}}"#;
    let document = document(json);
    let stub = Stub::failing(0, "no module fits");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Invalid { path, .. }) => assert_eq!(path, "root.data"),
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn a_content_error_names_the_data_field_of_a_barcode() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC"}}"#;
    let document = document(json);
    let stub = Stub::failing(0, "no bar fits");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Invalid { path, .. }) => assert_eq!(path, "root.data"),
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn a_raster_barcode_band_carries_the_default_module() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC"}}"#;
    let document = document(json);
    let stub = Stub::new();
    to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();
    let bands = stub.bands();
    let barcodes: Vec<_> = bands
        .iter()
        .flat_map(|band| band.parts.iter())
        .filter(|part| matches!(part, Part::Barcode { .. }))
        .collect();
    assert_eq!(barcodes.len(), 1);
    assert!(matches!(barcodes[0], Part::Barcode { module: 3, .. }));
}

#[test]
fn a_part_index_past_the_band_is_a_render_error() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let document = document(json);
    let stub = Stub::failing(7, "no glyph");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert_eq!(reason, "the rasterizer reported a part that does not exist");
        }
        other => panic!("expected a render error, got {other:?}"),
    }
}

#[test]
fn a_render_error_is_a_render_error() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let document = document(json);
    let stub = Stub::render_failing("no font is loaded");
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert_eq!(reason, "no font is loaded");
        }
        other => panic!("expected a render error, got {other:?}"),
    }
}

#[test]
fn an_image_that_is_not_png_or_jpeg_is_invalid_even_at_zero_height() {
    let json = r#"{"schema":1,"root":{"type":"image","data":"AA=="}}"#;
    match error_of(json, &tm_t20iii()) {
        Error::Invalid { path, reason } => {
            assert_eq!(path, "root.data");
            assert_eq!(reason, "image data is not a PNG or JPEG");
        }
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

#[test]
fn ink_past_the_media_names_the_part_and_both_widths() {
    // Two images that each fit the grid overflow the row; the second one ends
    // past the 576-dot media edge.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"image","data":"{LOGO}","style":{{"width":400}}}},
            {{"type":"image","data":"{LOGO}","style":{{"width":400}}}}
        ]}}}}"#
    );
    let error = error_of(&json, &tm_t20iii());
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(
        error_reason(&error),
        "ink is 800 dots wide but the media is 576 dots wide"
    );
}

#[test]
fn a_barcode_narrower_than_its_symbol_names_both_widths() {
    let json = r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC",
        "style":{"width":30}}}"#;
    let error = error_of(json, &tm_t20iii());
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a barcode is 136 dots wide at the 2-dot module but its box is 30 dots"
    );
}

#[test]
fn a_qr_narrower_than_its_symbol_names_both_widths() {
    let json = r#"{"schema":1,"root":{"type":"row","style":{"width":100},"children":[
        {"type":"qr","data":"hi","style":{"flex_shrink":1}}
    ]}}"#;
    let error = error_of(json, &tm_t20iii());
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "a QR code is 126 dots wide at the 6-dot module but its box is 100 dots"
    );
}

#[test]
fn every_line_of_a_shaped_leaf_is_shaped() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"مرحبا hello\nworld"}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());

    let modes: Vec<TextMode> = bands[0]
        .parts
        .iter()
        .map(|part| match part {
            Part::Text { mode, .. } => *mode,
            other => panic!("expected a text part, got {other:?}"),
        })
        .collect();
    assert_eq!(modes, [TextMode::Shaped, TextMode::Shaped]);
}

#[test]
fn a_shaped_part_uses_the_leaf_stride_and_line_box() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"مرحبا hello\nworld"}}"#;
    let (_, bands, _) = raster_ops(json, &tm_t20iii());

    let positions: Vec<(u16, u16, u16, u16)> = bands[0]
        .parts
        .iter()
        .map(|part| match part {
            Part::Text {
                x,
                y,
                width,
                height,
                ..
            } => (*x, *y, *width, *height),
            other => panic!("expected a text part, got {other:?}"),
        })
        .collect();
    assert_eq!(positions, [(0, 0, 576, 34), (0, 34, 576, 34)]);
}

#[test]
fn an_unbreakable_shaped_run_wider_than_its_box_is_invalid() {
    let text = "مرحبا بكم في المقهى";
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":96}}}}}}"#
    );
    let dots = display_width(text) as u16 * 12;
    match error_of(&json, &tm_t20iii()) {
        Error::Invalid { path, reason } => {
            assert_eq!(path, "root.content");
            assert_eq!(
                reason,
                format!("shaped text is {dots} dots wide but its box is 96 dots")
            );
        }
        other => panic!("expected an invalid error, got {other:?}"),
    }
}

/// A full fixture with every content kind and both controls.
fn fixture() -> String {
    format!(
        r#"{{"schema":1,"root":{{"type":"column","style":{{"gap":8}},"children":[
            {{"type":"text","content":"KOPI SENJA","style":{{"size":[2,2],"bold":true,"align":"center"}}}},
            {{"type":"divider","char":"="}},
            {{"type":"row","style":{{"justify":"space-between"}},"children":[
                {{"type":"text","content":"Latte x2","style":{{"width":"70%"}}}},
                {{"type":"text","content":"56.000","style":{{"width":"12ch","align":"right"}}}}
            ]}},
            {{"type":"image","data":"{LOGO}"}},
            {{"type":"qr","data":"hi"}},
            {{"type":"barcode","kind":"code128","data":"ABC"}},
            {{"type":"feed","lines":2}},
            {{"type":"cut","mode":"partial"}}
        ]}}}}"#
    )
}

#[test]
fn raster_output_is_the_same_on_two_brands() {
    let json = fixture();
    let document = document(&json);
    let left = Stub::new();
    let right = Stub::new();
    let t20 = to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &left,
    )
    .unwrap();
    let p80 = to_ops_with(
        &document,
        &tm_p80(),
        &Options::default().mode(RenderMode::Raster),
        &right,
    )
    .unwrap();

    assert_eq!(left.bands(), right.bands(), "recorded bands differ");
    let left_profiles = left.profiles();
    let right_profiles = right.profiles();
    assert_eq!(left_profiles.len(), right_profiles.len());
    for (left, right) in left_profiles.iter().zip(&right_profiles) {
        // The two brands print on different paper widths in millimeters; only
        // these fields can change a drawn bitmap.
        assert_eq!(left.id, right.id, "recorded draw profile ids differ");
        assert!(left.fonts_empty && right.fonts_empty);
        assert!(left.code_pages_empty && right.code_pages_empty);
        assert_eq!(left.caps, right.caps, "recorded capabilities differ");
        assert_eq!(left.media.dpi, right.media.dpi, "recorded dpi differs");
        assert_eq!(
            left.media.width_dots, right.media.width_dots,
            "recorded paper widths differ"
        );
    }
    assert_eq!(t20, p80, "op lists differ");
    assert_eq!(
        escpos::encode(&t20, &tm_t20iii()).unwrap(),
        escpos::encode(&p80, &tm_p80()).unwrap(),
        "byte streams differ"
    );
}

#[test]
fn auto_right_aligned_output_differs_between_the_brands() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Total","style":{"align":"right"}}}"#;
    let document = document(json);
    let left = Stub::new();
    let right = Stub::new();
    let t20 = to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Auto),
        &left,
    )
    .unwrap();
    let p80 = to_ops_with(
        &document,
        &tm_p80(),
        &Options::default().mode(RenderMode::Auto),
        &right,
    )
    .unwrap();

    assert_ne!(t20, p80, "native alignment follows the profile grid");
    assert_eq!((left.draws(), right.draws()), (0, 0));
}

/// A comparable summary of a lowering result.
#[derive(Debug, PartialEq)]
enum Outcome {
    Ops(Vec<Op>),
    Unsupported {
        path: Option<String>,
        reason: String,
    },
    Invalid {
        path: String,
        reason: String,
    },
    Render {
        path: Option<String>,
        reason: String,
    },
}

fn outcome(result: Result<Vec<Op>, Error>) -> Outcome {
    match result {
        Ok(ops) => Outcome::Ops(ops),
        Err(Error::Unsupported { path, reason }) => Outcome::Unsupported { path, reason },
        Err(Error::Invalid { path, reason }) => Outcome::Invalid { path, reason },
        Err(Error::Render { path, reason }) => Outcome::Render { path, reason },
        Err(other) => panic!("unexpected error: {other:?}"),
    }
}

const TEXTS: &[&str] = &[
    "A",
    "Hello",
    "漢字",
    "مرحبا",
    "Total 12.500",
    "%",
    "e\u{301}",
    "\u{00AD}",
];

fn style_strategy() -> impl Strategy<Value = Style> {
    prop::sample::select(vec![
        Style::default(),
        Style {
            align: Some(TextAlign::Right),
            ..Style::default()
        },
        Style {
            align: Some(TextAlign::Center),
            size: Some([2, 2]),
            ..Style::default()
        },
        Style {
            bold: Some(true),
            underline: Some(true),
            ..Style::default()
        },
        Style {
            width: Some(Length::Chars(12)),
            wrap: Some(false),
            ..Style::default()
        },
        Style {
            width: Some(Length::Percent(50)),
            ..Style::default()
        },
    ])
}

fn content_strategy() -> impl Strategy<Value = Node> {
    let text =
        (prop::sample::select(TEXTS.to_vec()), style_strategy()).prop_map(|(content, style)| {
            Node::Text(Text {
                content: content.to_owned(),
                style,
            })
        });
    let divider = style_strategy().prop_map(|style| {
        Node::Divider(Divider {
            fill: Some('='),
            style,
        })
    });
    let image = Just(Node::Image(Image {
        data: String::from(LOGO),
        width: None,
        dither: None,
        style: Style::default(),
    }));
    let qr = (
        prop::sample::select(vec!["hi", "12345"]),
        prop::sample::select(vec![None, Some(4u8)]),
        prop::sample::select(vec![None, Some(Ecc::L)]),
        style_strategy(),
    )
        .prop_map(|(data, module, ecc, style)| {
            Node::Qr(Qr {
                data: data.to_owned(),
                module,
                ecc,
                style,
            })
        });
    let barcode = (
        prop::sample::select(vec!["ABC", "1234"]),
        prop::sample::select(vec![None, Some(40u16)]),
        prop::sample::select(vec![None, Some(Hri::None)]),
        prop::sample::select(vec![
            Style::default(),
            Style {
                width: Some(Length::Dots(30)),
                ..Style::default()
            },
        ]),
    )
        .prop_map(|(data, height, hri, style)| {
            Node::Barcode(Barcode {
                kind: BarcodeKind::Code128,
                data: data.to_owned(),
                height,
                hri,
                style,
            })
        });
    let spacer = style_strategy().prop_map(|style| Node::Spacer(Spacer { style }));

    prop_oneof![text, divider, image, qr, barcode, spacer]
}

fn control_strategy() -> impl Strategy<Value = Node> {
    prop_oneof![
        (0u8..3).prop_map(|lines| Node::Feed(Feed { lines })),
        prop::sample::select(vec![
            Node::Cut(Cut {
                mode: Some(CutMode::Full)
            }),
            Node::Cut(Cut {
                mode: Some(CutMode::Partial)
            }),
            Node::Drawer(Drawer { pin: Some(2) }),
            Node::Drawer(Drawer { pin: Some(5) }),
        ]),
    ]
}

fn node_strategy() -> impl Strategy<Value = Node> {
    let column = prop::collection::vec(prop_oneof![content_strategy(), control_strategy()], 0..4)
        .prop_map(|children| {
            Node::Column(Container {
                style: Style {
                    gap: Some(Length::Dots(8)),
                    ..Style::default()
                },
                children,
            })
        });
    let row = prop::collection::vec(content_strategy(), 0..3).prop_map(|children| {
        Node::Row(Container {
            style: Style {
                justify: Some(Justify::SpaceBetween),
                ..Style::default()
            },
            children,
        })
    });
    prop_oneof![content_strategy(), control_strategy(), column, row]
}

fn document_strategy() -> impl Strategy<Value = Document> {
    // At least one content node, so the brand comparison sees ink.
    (
        content_strategy(),
        prop::collection::vec(node_strategy(), 0..3),
    )
        .prop_map(|(first, mut rest)| {
            rest.insert(0, first);
            Document::new(Node::Column(Container {
                style: Style::default(),
                children: rest,
            }))
        })
}

/// Text the native one-cell path prints on TM-T20III.
const NATIVE_TEXTS: &[&str] = &["A", "Hello", "Total 12.500", "1234"];

fn native_style_strategy() -> impl Strategy<Value = Style> {
    prop::sample::select(vec![
        Style::default(),
        Style {
            align: Some(TextAlign::Right),
            ..Style::default()
        },
        Style {
            align: Some(TextAlign::Center),
            size: Some([2, 2]),
            ..Style::default()
        },
        Style {
            bold: Some(true),
            underline: Some(true),
            ..Style::default()
        },
    ])
}

fn native_text_strategy() -> impl Strategy<Value = Node> {
    (
        prop::sample::select(NATIVE_TEXTS.to_vec()),
        native_style_strategy(),
    )
        .prop_map(|(content, style)| {
            Node::Text(Text {
                content: content.to_owned(),
                style,
            })
        })
}

fn native_content_strategy() -> impl Strategy<Value = Node> {
    let text = native_text_strategy();
    let divider = Just(Node::Divider(Divider {
        fill: Some('='),
        style: Style::default(),
    }));
    let qr = Just(Node::Qr(Qr {
        data: String::from("hi"),
        module: None,
        ecc: None,
        style: Style::default(),
    }));
    let barcode = Just(Node::Barcode(Barcode {
        kind: BarcodeKind::Code128,
        data: String::from("ABC"),
        height: None,
        hri: None,
        style: Style::default(),
    }));
    prop_oneof![text, divider, qr, barcode]
}

fn fallback_content_strategy() -> impl Strategy<Value = Node> {
    prop_oneof![
        Just(Node::Text(Text {
            content: String::from("漢字"),
            style: Style::default(),
        })),
        Just(Node::Text(Text {
            content: String::from("مرحبا"),
            style: Style::default(),
        })),
        Just(Node::Image(Image {
            data: String::from(LOGO),
            width: None,
            dither: None,
            style: Style::default(),
        })),
    ]
}

fn native_document_strategy() -> impl Strategy<Value = Document> {
    (
        native_content_strategy(),
        prop::collection::vec(
            prop_oneof![native_content_strategy(), control_strategy()],
            0..3,
        ),
    )
        .prop_map(|(first, mut rest)| {
            rest.insert(0, first);
            Document::new(Node::Column(Container {
                style: Style::default(),
                children: rest,
            }))
        })
}

fn mixed_document_strategy() -> impl Strategy<Value = Document> {
    (
        native_text_strategy(),
        fallback_content_strategy(),
        prop::collection::vec(
            prop_oneof![
                native_content_strategy(),
                fallback_content_strategy(),
                control_strategy()
            ],
            0..3,
        ),
    )
        .prop_map(|(native, fallback, mut rest)| {
            rest.insert(0, fallback);
            rest.insert(0, native);
            Document::new(Node::Column(Container {
                style: Style::default(),
                children: rest,
            }))
        })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 48,
        ..ProptestConfig::default()
    })]

    #[test]
    fn raster_output_is_brand_independent_for_generated_documents(document in document_strategy()) {
        let left = Stub::new();
        let right = Stub::new();
        let t20 = to_ops_with(&document, &tm_t20iii(), &Options::default().mode(RenderMode::Raster), &left);
        let p80 = to_ops_with(&document, &tm_p80(), &Options::default().mode(RenderMode::Raster), &right);

        prop_assert_eq!(outcome(t20), outcome(p80));
        prop_assert_eq!(left.bands(), right.bands());
    }
}

fn auto_ops(json: &str, profile: &Profile) -> (Vec<Op>, Vec<Band>, usize) {
    let document = document(json);
    let stub = Stub::new();
    let ops = to_ops_with(
        &document,
        profile,
        &Options::default().mode(RenderMode::Auto),
        &stub,
    )
    .unwrap();
    (ops, stub.bands(), stub.draws())
}

fn has_text(ops: &[Op], text: &str) -> bool {
    ops.iter()
        .any(|op| matches!(op, Op::Text(found) if found == text))
}

/// One recorded bitmap: width, height and packed rows.
type RecordedBitmap = (u16, u16, Vec<u8>);

/// Ops, recorded bitmaps and draw count for an Auto lowering.
type AutoBitmaps = (Vec<Op>, Vec<RecordedBitmap>, usize);

/// Lowers `json` in Auto mode and returns the ops, the recorded bitmaps and
/// the draws.
fn auto_bitmaps(json: &str, profile: &Profile) -> AutoBitmaps {
    let document = document(json);
    let stub = Stub::new();
    let ops = to_ops_with(
        &document,
        profile,
        &Options::default().mode(RenderMode::Auto),
        &stub,
    )
    .unwrap();
    (ops, stub.bitmaps(), stub.draws())
}

/// Concatenates the bitmap data of every raster chunk.
fn joined_raster_data(ops: &[Op]) -> Vec<u8> {
    let mut data = Vec::new();
    for bitmap in rasters(ops) {
        data.extend_from_slice(bitmap.data());
    }
    data
}

#[test]
fn auto_on_star_draws_barcode_text_above_the_bars() {
    for hri in ["above", "both"] {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"barcode","kind":"code128","data":"A","hri":"{hri}"}}}}"#
        );
        let (ops, bitmaps, draws) = auto_bitmaps(&json, &star_profile());
        assert_eq!(draws, 1, "{hri}");
        assert_eq!(bitmaps.len(), 1, "{hri}");
        assert!(
            !ops.iter().any(|op| matches!(op, Op::Barcode { .. })),
            "{hri}"
        );
        assert_eq!(
            joined_raster_data(&ops).as_slice(),
            bitmaps[0].2.as_slice(),
            "{hri}"
        );
    }
}

#[test]
fn auto_on_star_draws_a_qr_module_over_eight() {
    let json = r#"{"schema":1,"root":{"type":"qr","data":"hi","module":9}}"#;
    let (ops, bitmaps, draws) = auto_bitmaps(json, &star_profile());
    assert_eq!(draws, 1);
    assert_eq!(bitmaps.len(), 1);
    assert!(!ops.iter().any(|op| matches!(op, Op::Qr { .. })));
    assert_eq!(joined_raster_data(&ops).as_slice(), bitmaps[0].2.as_slice());
}

#[test]
fn auto_on_star_sm_l200_draws_a_qr_version_over_nine() {
    let mut profile = star_profile();
    profile.caps.max_qr_version = 9;
    // 231 bytes at ECC L needs version 10.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"qr","data":"{}","ecc":"l","module":1}}}}"#,
        "A".repeat(231)
    );
    let (ops, bitmaps, draws) = auto_bitmaps(&json, &profile);
    assert_eq!(draws, 1);
    assert_eq!(bitmaps.len(), 1);
    assert!(!ops.iter().any(|op| matches!(op, Op::Qr { .. })));
    assert_eq!(joined_raster_data(&ops).as_slice(), bitmaps[0].2.as_slice());
}

#[test]
fn auto_on_star_draws_text_over_the_magnification_limit() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi","style":{"size":[7,1]}}}"#;
    let (ops, bitmaps, draws) = auto_bitmaps(json, &star_profile());
    assert_eq!(draws, 1);
    assert_eq!(bitmaps.len(), 1);
    assert!(!has_text(&ops, "Hi"));
    assert_eq!(joined_raster_data(&ops).as_slice(), bitmaps[0].2.as_slice());
}

#[test]
fn auto_draws_only_the_band_that_needs_a_bitmap() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"A"},
        {"type":"text","content":"漢字"},
        {"type":"text","content":"B"}
    ]}}"#;
    let (ops, bands, draws) = auto_ops(json, &tm_t20iii());

    assert!(has_text(&ops, "A"));
    assert!(has_text(&ops, "B"));
    assert!(!has_text(&ops, "漢字"));
    assert!(!has_text(&ops, "?"), "nothing is substituted");
    assert_eq!(draws, 1);
    assert_eq!(bands.len(), 1);
    assert_eq!(rasters(&ops).len(), 1);
    assert_eq!(
        bands[0].parts[0],
        Part::Text {
            text: String::from("漢字"),
            mode: TextMode::Cell,
            x: 0,
            y: 0,
            width: 48,
            height: 24,
            align: TextAlign::Left,
            size: [1, 1],
            font: Font::A,
            bold: false,
        }
    );
}

#[test]
fn auto_draws_on_the_target_cells_and_profile() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"漢字","style":{"align":"right"}}}"#;
    let document = document(json);
    let stub = Stub::new();
    let profile = tm_p80();
    let ops = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &stub,
    )
    .unwrap();

    assert!(ops.iter().all(|op| !matches!(op, Op::Text(_))));
    let bands = stub.bands();
    assert_eq!(bands.len(), 1);
    assert_eq!(bands[0].width, 552);
    match &bands[0].parts[0] {
        Part::Text { x, width, .. } => assert_eq!((*x, *width), (494, 52)),
        other => panic!("expected a text part, got {other:?}"),
    }
    assert_eq!(
        stub.profiles()[0].id,
        "TM-P80",
        "Auto draws with the target profile"
    );
}

#[test]
fn auto_right_aligned_ink_reaches_the_paper_edge_on_forty_two_columns() {
    // Font A at 42 columns is 13 dots wide, so the grid reaches the 546-dot
    // paper edge. The line box ends at 546 and the canvas rounds up to 552;
    // only blank columns 546 to 551 pass the edge.
    let json =
        r#"{"schema":1,"root":{"type":"text","content":"e\u0301","style":{"align":"right"}}}"#;
    for id in ["TM-T20II-42col", "TM-P80-42col"] {
        let profile = profile::by_id(id).unwrap();
        let document = document(json);
        let stub = Stub::new();
        let ops = to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Auto),
            &stub,
        )
        .unwrap();

        let bands = stub.bands();
        assert_eq!(bands[0].width, 552, "{id}");
        match &bands[0].parts[0] {
            Part::Text { x, width, .. } => assert_eq!((*x, *width), (533, 13), "{id}"),
            other => panic!("expected a text part, got {other:?}"),
        }

        let bytes = escpos::encode(&ops, &profile).unwrap();
        let header = bytes
            .windows(4)
            .position(|window| window == [0x1D, 0x76, 0x30, 0x00])
            .expect("a GS v 0 command");
        assert_eq!(
            (bytes[header + 4], bytes[header + 5]),
            (69, 0),
            "{id} declares 69 bytes of width"
        );
    }
}

#[test]
fn auto_draws_an_image_band() {
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"text","content":"Hi"}},
            {{"type":"image","data":"{LOGO}"}}
        ]}}}}"#
    );
    let (ops, bands, draws) = auto_ops(&json, &tm_t20iii());

    assert!(has_text(&ops, "Hi"));
    assert_eq!(draws, 1);
    assert!(matches!(bands[0].parts[0], Part::Image { .. }));
    let rows: u16 = rasters(&ops).iter().map(|bitmap| bitmap.height()).sum();
    assert_eq!(rows, 50);
}

#[test]
fn auto_draws_shaped_text_that_a_code_page_could_encode() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"مرحبا"}}"#;
    let (ops, bands, _) = auto_ops(json, &profile::by_id("TM-T88V").unwrap());

    assert!(
        ops.iter().all(|op| !matches!(op, Op::Text(_))),
        "shaped text is never printed natively: {ops:?}"
    );
    assert_eq!(rasters(&ops).len(), 1);
    match &bands[0].parts[0] {
        Part::Text {
            mode,
            height,
            width,
            ..
        } => {
            assert_eq!(*mode, TextMode::Shaped);
            assert_eq!((*height, *width), (30, 504));
        }
        other => panic!("expected a shaped text part, got {other:?}"),
    }
}

#[test]
fn auto_draws_text_that_no_code_page_encodes() {
    let profile = bare(&[(0, "CP437")], raster_caps());
    let json = r#"{"schema":1,"root":{"type":"text","content":"Ж"}}"#;
    let (ops, bands, _) = auto_ops(json, &profile);

    assert!(ops.iter().all(|op| !matches!(op, Op::Text(_))));
    assert_eq!(rasters(&ops).len(), 1);
    assert_eq!(bands[0].parts.len(), 1);
}

#[test]
fn a_percent_on_a_cp864_only_profile_is_drawn() {
    let profile = bare(&[(0, "CP864")], raster_caps());
    let (ops, _, _) = auto_ops(
        r#"{"schema":1,"root":{"type":"text","content":"%"}}"#,
        &profile,
    );

    assert!(ops.iter().all(|op| !matches!(op, Op::Text(_))));
    assert_eq!(rasters(&ops).len(), 1);

    let (ops, _, draws) = auto_ops(
        r#"{"schema":1,"root":{"type":"text","content":"A"}}"#,
        &profile,
    );
    assert!(has_text(&ops, "A"), "ASCII stays native");
    assert_eq!(draws, 0);
}

#[test]
fn a_character_that_is_not_one_cell_wide_is_drawn() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"a\u00ADb"}}"#;
    let (ops, bands, _) = auto_ops(json, &tm_t20iii());

    assert!(ops.iter().all(|op| !matches!(op, Op::Text(_))));
    assert_eq!(rasters(&ops).len(), 1);
    assert_eq!(
        bands[0].parts[0],
        Part::Text {
            text: String::from("a\u{00AD}b"),
            mode: TextMode::Cell,
            x: 0,
            y: 0,
            width: 24,
            height: 24,
            align: TextAlign::Left,
            size: [1, 1],
            font: Font::A,
            bold: false,
        }
    );
}

#[test]
fn a_native_band_after_a_bitmap_reselects_the_code_page() {
    // A selects a page, the raster band resets the selection, and B must
    // select the same page again.
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"A"},
        {"type":"text","content":"漢字"},
        {"type":"text","content":"B"}
    ]}}"#;
    let (ops, _, _) = auto_ops(json, &tm_t20iii());

    let first_raster = ops
        .iter()
        .position(|op| matches!(op, Op::Raster(_)))
        .expect("a raster band");
    assert!(
        ops[..first_raster]
            .iter()
            .any(|op| matches!(op, Op::CodePage(_))),
        "the first text band selects a page: {ops:?}"
    );

    let last_raster = ops
        .iter()
        .rposition(|op| matches!(op, Op::Raster(_)))
        .expect("a raster band");
    let tail = &ops[last_raster + 1..];
    let page = tail
        .iter()
        .position(|op| matches!(op, Op::CodePage(_)))
        .expect("the code page is selected again");
    let text = tail
        .iter()
        .position(|op| matches!(op, Op::Text(found) if found == "B"))
        .expect("the next text prints");
    assert!(page < text, "the page comes before the text: {tail:?}");
}

#[test]
fn a_bitmap_of_the_wrong_size_is_a_render_error() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#;
    let document = document(json);
    let stub = Stub::wrong_size();
    match to_ops_with(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
        &stub,
    ) {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert_eq!(reason, "the rasterizer returned a different bitmap size");
        }
        other => panic!("expected a render error, got {other:?}"),
    }
}

#[test]
fn an_empty_band_emits_no_ops_and_the_gap_is_fed() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":""},
        {"type":"text","content":"Hi"}
    ]}}"#;
    let (ops, bands, draws) = raster_ops(json, &tm_t20iii());

    assert_eq!(draws, 1, "the empty band is never drawn");
    assert_eq!(bands.len(), 1);
    assert_eq!(ops[4], Op::FeedDots(34), "the empty band advances nothing");
    assert!(
        matches!(ops[5], Op::Raster(_)),
        "the raster chunk follows: {ops:?}"
    );
    assert_eq!(ops[6], Op::FeedDots(10), "the last stride is fed");
}

/// Asserts that no text is pending at any raster operation.
fn check_pending_text(ops: &[Op]) -> Result<(), String> {
    let mut pending = false;
    for op in ops {
        if matches!(op, Op::Raster(_)) && pending {
            return Err(format!("text is pending before {op:?}"));
        }
        match op {
            Op::Text(_) => pending = true,
            Op::Init
            | Op::LineFeed
            | Op::FeedDots(_)
            | Op::FeedLines(_)
            | Op::Qr { .. }
            | Op::Barcode { .. }
            | Op::Raster(_) => pending = false,
            _ => {}
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        ..ProptestConfig::default()
    })]

    #[test]
    fn no_text_is_pending_at_any_raster(document in mixed_document_strategy()) {
        let stub = Stub::new();
        if let Ok(ops) = to_ops_with(&document, &tm_t20iii(), &Options::default().mode(RenderMode::Auto), &stub) {
            prop_assert!(
                ops.iter().any(|op| matches!(op, Op::Text(_))),
                "the native text prints: {ops:?}"
            );
            prop_assert!(
                !rasters(&ops).is_empty(),
                "the fallback band is drawn after the text: {ops:?}"
            );
            if let Err(reason) = check_pending_text(&ops) {
                prop_assert!(false, "{}", reason);
            }
        }
        let stub = Stub::new();
        if let Ok(ops) = to_ops_with(&document, &tm_t20iii(), &Options::default().mode(RenderMode::Raster), &stub) {
            prop_assert!(
                !rasters(&ops).is_empty(),
                "Raster mode draws the content: {ops:?}"
            );
            if let Err(reason) = check_pending_text(&ops) {
                prop_assert!(false, "{}", reason);
            }
        }
    }

    #[test]
    fn auto_matches_the_native_encoder_and_never_draws(document in native_document_strategy()) {
        let profile = tm_t20iii();
        let native = slipkit_core::to_ops(&document, &profile, &Options::default().mode(RenderMode::Auto));
        let Ok(native_ops) = native else { return Ok(()) };
        prop_assert!(
            native_ops.iter().any(|op| matches!(
                op,
                Op::Text(_) | Op::Qr { .. } | Op::Barcode { .. }
            )),
            "the document prints content: {native_ops:?}"
        );
        let stub = Stub::new();
        let drawn = to_ops_with(&document, &profile, &Options::default().mode(RenderMode::Auto), &stub);

        prop_assert_eq!(outcome(drawn), Outcome::Ops(native_ops.clone()));
        prop_assert_eq!(stub.draws(), 0);
        let bytes = escpos::encode(&native_ops, &profile).unwrap();
        prop_assert_eq!(
            slipkit_core::encode(&document, &profile, &Options::default().mode(RenderMode::Auto)).unwrap(),
            bytes
        );
    }
}

/// Total paper advance in dots at 203 dpi.
fn printed_dots(ops: &[Op]) -> u32 {
    let mut spacing = 34; // 1/6 inch at 203 dpi
    let mut total = 0;
    for op in ops {
        match op {
            Op::LineSpacing(value) => spacing = u32::from(*value),
            Op::LineSpacingDefault => spacing = 34,
            Op::LineFeed => total += spacing,
            Op::FeedLines(lines) => total += u32::from(*lines) * spacing,
            Op::FeedDots(dots) => total += u32::from(*dots),
            Op::Raster(bitmap) => total += u32::from(bitmap.height()),
            _ => {}
        }
    }
    total
}

#[test]
fn native_and_raster_agree_on_the_paper_used_at_the_end() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"Total\n"}}"#;
    let document = document(json);
    let profile = tm_t20iii();
    let native = slipkit_core::to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    let stub = Stub::new();
    let raster = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();

    assert_eq!(printed_dots(&native), 68);
    assert_eq!(printed_dots(&raster), 68);
    assert_eq!(rasters(&raster).len(), 1);
    assert!(
        raster.contains(&Op::FeedDots(44)),
        "the trailing empty line is fed: {raster:?}"
    );
}

#[test]
fn a_document_that_ends_in_a_cut_is_not_fed_twice() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Total\n"},
        {"type":"cut","mode":"partial"}
    ]}}"#;
    let document = document(json);
    let profile = tm_t20iii();
    let native = slipkit_core::to_ops(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    let stub = Stub::new();
    let raster = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();

    assert_eq!(printed_dots(&native), printed_dots(&raster));
    let feeds: Vec<&Op> = raster
        .iter()
        .filter(|op| matches!(op, Op::FeedDots(_)))
        .collect();
    assert_eq!(feeds, [&Op::FeedDots(44)], "paper is fed once: {raster:?}");
    let feed = raster
        .iter()
        .position(|op| matches!(op, Op::FeedDots(44)))
        .expect("the trailing feed");
    let cut = raster
        .iter()
        .position(|op| matches!(op, Op::Cut(_)))
        .expect("the cut");
    assert!(feed < cut, "the feed comes before the cut: {raster:?}");
}

#[test]
fn auto_also_feeds_a_drawn_last_band_to_its_layout_bottom() {
    let json = r#"{"schema":1,"root":{"type":"text","content":"漢字\n"}}"#;
    let profile = tm_t20iii();
    let (ops, _, draws) = auto_ops(json, &profile);

    assert_eq!(draws, 1);
    assert!(
        ops.contains(&Op::FeedDots(44)),
        "the drawn band feeds its empty line: {ops:?}"
    );
    assert_eq!(printed_dots(&ops), 68);
}

#[test]
fn a_2100_line_document_lowers_every_line_in_both_modes() {
    let lines: Vec<String> = (0..2100).map(|i| format!("line {i}")).collect();
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[{}]}}}}"#,
        lines
            .iter()
            .map(|line| format!(r#"{{"type":"text","content":"{line}"}}"#))
            .collect::<Vec<_>>()
            .join(",")
    );
    for id in ["generic-80mm", "TSP100IV"] {
        let profile = profile::by_id(id).unwrap();
        for (mode, drawn) in [(RenderMode::Auto, false), (RenderMode::Raster, true)] {
            let stub = Stub::new();
            let ops = to_ops_with(
                &document(&json),
                &profile,
                &Options::default().mode(mode),
                &stub,
            )
            .unwrap();
            let texts: Vec<String> = if drawn {
                assert_eq!(stub.bands().len(), 2100, "{id} {mode:?}");
                stub.bands()
                    .iter()
                    .flat_map(|band| band.parts.iter())
                    .filter_map(|part| match part {
                        Part::Text { text, .. } => Some(text.clone()),
                        _ => None,
                    })
                    .collect()
            } else {
                assert!(!ops.iter().any(|op| matches!(op, Op::Raster(_))));
                ops.iter()
                    .filter_map(|op| match op {
                        Op::Text(text) => Some(text.clone()),
                        _ => None,
                    })
                    .collect()
            };
            assert_eq!(texts, lines, "{id} {mode:?}");
            slipkit_core::protocol::encode(&ops, &profile).unwrap();
        }
    }
}

const TALL: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAADICAAAAAAMmdQpAAAADklEQVR42mNgGAWDCQAAAZAAAc7TXogAAAAASUVORK5CYII=";

#[test]
fn a_tall_image_is_a_render_error() {
    let json = format!(r#"{{"schema":1,"root":{{"type":"image","data":"{TALL}","width":576}}}}"#);
    let profile = profile::by_id("generic-80mm").unwrap();
    let error = error_of(&json, &profile);
    assert_eq!(error.path(), Some("root"));
    assert_eq!(error_reason(&error), "the page is too tall to draw");
}

#[test]
fn a_band_too_tall_names_the_lowest_part() {
    // The 1x200 image at width 576 is far taller than a bitmap; the text is the
    // topmost member, so the path must name the image, not the band's first
    // member.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"text","content":"x"}},
            {{"type":"image","data":"{TALL}","width":576}}]}}}}"#
    );
    let error = error_of(&json, &profile::by_id("generic-80mm").unwrap());
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(error_reason(&error), "the page is too tall to draw");
}

#[test]
fn a_band_too_tall_names_the_part_with_the_lowest_bottom() {
    // The 328-dot image is 65,600 dots tall, past the bitmap range, but the
    // column's last image ends at 68,000 dots, which is lower.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"image","data":"{TALL}","width":328}},
            {{"type":"column","children":[
                {{"type":"image","data":"{TALL}","width":240}},
                {{"type":"image","data":"{TALL}","width":100}}]}}]}}}}"#
    );
    let error = error_of(&json, &profile::by_id("generic-80mm").unwrap());
    assert_eq!(error.path(), Some("root.children[1].children[1]"));
    assert_eq!(error_reason(&error), "the page is too tall to draw");
}

#[test]
fn a_band_too_tall_names_the_tallest_text() {
    // The band bottom is 65,542 dots, past the bitmap range, and comes from the
    // second child; the first child only reaches 24 dots.
    let tall = "a\\n".repeat(1927) + "a";
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"text","content":"x"}},
            {{"type":"text","content":"{tall}"}}]}}}}"#
    );
    let error = error_of(&json, &tm_t20iii());
    assert_eq!(error.path(), Some("root.children[1]"));
    assert_eq!(error_reason(&error), "the page is too tall to draw");
}

#[test]
fn a_band_bottom_tie_names_the_first_part() {
    // Equal bottoms keep the first part that reaches the limit.
    let tall = "a\\n".repeat(1927) + "a";
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"row","children":[
            {{"type":"text","content":"{tall}"}},
            {{"type":"text","content":"{tall}"}}]}}}}"#
    );
    let error = error_of(&json, &tm_t20iii());
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(error_reason(&error), "the page is too tall to draw");
}

/// A row with a grown item name and a right-aligned ten-cell price.
fn price_row(name: &str, gap: bool) -> String {
    let style = if gap { r#","style":{"gap":4}"# } else { "" };
    format!(
        r#"{{"type":"row"{style},"children":[
            {{"type":"text","content":"{name}","style":{{"flex_grow":1}}}},
            {{"type":"text","content":"56.000","style":{{"width":"10ch","align":"right"}}}}
        ]}}"#
    )
}

#[test]
fn the_price_column_keeps_one_right_edge() {
    // A 38-cell name fills the row beside the ten-cell price. The four-dot
    // gap shrinks the price box to 116 dots and its floored cell count to
    // nine, so a placement from the left edge lands one cell short.
    let name = "N".repeat(38);
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[{},{}]}}}}"#,
        price_row(&name, false),
        price_row(&name, true)
    );
    let profile = tm_t20iii();
    let stub = Stub::new();
    let document = document(&json);
    to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();

    let cell_width = u32::from(profile.cell(Font::A).width);
    let grid_cells = u32::from(profile.media.width_dots.unwrap()) / cell_width;
    let mut endings = Vec::new();
    for band in stub.bands() {
        for part in band.parts {
            if let Part::Text { text, x, width, .. } = part
                && text == "56.000"
            {
                endings.push(u32::from(x) + u32::from(width));
            }
        }
    }
    assert_eq!(endings.len(), 2, "one price per row: {endings:?}");
    assert!(
        endings.iter().all(|&end| end == grid_cells * cell_width),
        "the prices end at {endings:?}, not at the grid edge {}",
        grid_cells * cell_width
    );
}

#[test]
fn a_right_aligned_box_that_would_cross_its_left_edge_is_a_grid_error() {
    let json = r#"{"schema":1,"root":{"type":"row","style":{"justify":"end","font":"b"},"children":[
        {"type":"text","content":"1234567","style":{"width":64,"align":"right"}}
    ]}}"#;
    let profile = profile::by_id("generic-58mm").unwrap();
    let error = error_of(json, &profile);
    assert_eq!(error.path(), Some("root.children[0]"));
    assert_eq!(
        error_reason(&error),
        "a text line is wider than the print grid"
    );
}

#[test]
fn a_sub_cell_right_aligned_box_prints_at_the_left_cell() {
    let json = r#"{"schema":1,"root":{"type":"column","style":{"padding":6},"children":[
        {"type":"text","content":"x","style":{"width":1,"align":"right"}}
    ]}}"#;
    let profile = profile::by_id("generic-58mm").unwrap();
    let stub = Stub::new();
    let document = document(json);
    to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();
    let bands = stub.bands();
    match &bands[0].parts[0] {
        Part::Text { x, width, .. } => {
            assert_eq!((*x, *width), (12, 12), "the box prints at cell 1");
        }
        other => panic!("expected a text part, got {other:?}"),
    }
}

#[test]
fn a_right_aligned_edge_between_cells_uses_the_nearest_cell() {
    // Width 126 ends between cells 10 and 11 and rounds to 11.
    let json = r#"{"schema":1,"root":{"type":"text","content":"x","style":{"width":126,"align":"right"}}}"#;
    let profile = tm_t20iii();
    let stub = Stub::new();
    let document = document(json);
    to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();
    let bands = stub.bands();
    match &bands[0].parts[0] {
        Part::Text { x, width, .. } => {
            assert_eq!(
                u32::from(*x) + u32::from(*width),
                11 * 12,
                "the line ends on cell 11"
            );
        }
        other => panic!("expected a text part, got {other:?}"),
    }
}

#[test]
fn an_exact_fit_right_alignment_is_unchanged() {
    // The box right edge is cell 10. The line starts at cell 4 and ends
    // there, as the left-edge rule already did.
    let json = r#"{"schema":1,"root":{"type":"text","content":"56.000","style":{"width":120,"align":"right"}}}"#;
    let profile = tm_t20iii();
    let stub = Stub::new();
    let document = document(json);
    to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();
    let bands = stub.bands();
    match &bands[0].parts[0] {
        Part::Text { x, width, .. } => {
            assert_eq!((*x, *width), (48, 72), "the line fills cells 4 through 9");
        }
        other => panic!("expected a text part, got {other:?}"),
    }
}

#[test]
fn a_clamped_right_edge_that_fits_prints() {
    // Font B puts 42 cells on the 384-dot grid. The box right edge rounds
    // to cell 43, which the clamp holds at cell 42 in cell 37.
    let json = r#"{"schema":1,"root":{"type":"row","style":{"justify":"end","font":"b"},"children":[
        {"type":"text","content":"12345","style":{"width":84,"align":"right"}}
    ]}}"#;
    let profile = profile::by_id("generic-58mm").unwrap();
    let stub = Stub::new();
    let document = document(json);
    to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &stub,
    )
    .unwrap();
    let bands = stub.bands();
    match &bands[0].parts[0] {
        Part::Text { x, width, .. } => {
            assert_eq!(
                (u32::from(*x), u32::from(*x) + u32::from(*width)),
                (333, 378),
                "the price prints at cells 37 through 41"
            );
        }
        other => panic!("expected a text part, got {other:?}"),
    }
}

#[test]
fn a_right_aligned_line_wider_than_the_grid_is_a_grid_error() {
    let text = "x".repeat(60);
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"{text}","style":{{"width":720,"align":"right","wrap":false}}}}}}"#
    );
    let error = error_of(&json, &tm_t20iii());
    assert_eq!(error.path(), Some("root"));
    assert_eq!(
        error_reason(&error),
        "a text line is wider than the print grid"
    );
}

#[test]
fn profile_level_errors_have_no_path() {
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);

    let mut dpi = tm_t20iii();
    dpi.media.dpi = Some(300);
    let error = to_ops(&document, &dpi, &Options::default().mode(RenderMode::Auto)).unwrap_err();
    assert_eq!(error.path(), None);
    assert_eq!(
        error.to_string(),
        "unsupported: printer dpi does not fit the motion-unit command"
    );

    let no_raster = bare(&[(0, "CP437")], Capabilities::default());
    let error = to_ops_with(
        &document,
        &no_raster,
        &Options::default().mode(RenderMode::Raster),
        &Stub::new(),
    )
    .unwrap_err();
    assert_eq!(error.path(), None);
    assert_eq!(error.to_string(), "unsupported: no raster graphics on test");

    let error = to_ops(
        &document,
        &tm_t20iii(),
        &Options::default().mode(RenderMode::Raster),
    )
    .unwrap_err();
    assert_eq!(error.path(), None);
    assert_eq!(
        error.to_string(),
        "unsupported: raster output needs a rasterizer"
    );

    let mut star = profile::by_id("TSP100IV").unwrap();
    star.media.dpi = Some(200);
    let error = slipkit_core::encode(&document, &star, &Options::default().mode(RenderMode::Auto))
        .unwrap_err();
    assert_eq!(error.path(), None);
    assert_eq!(
        error.to_string(),
        "unsupported: StarPRNT needs 203 dpi, got 200"
    );
}

#[test]
fn a_wide_star_raster_band_names_the_rightmost_node() {
    // No fonts, so the grid comes from the 1200-dot width. "Normal" names no
    // yore table, so the text falls back to drawing and reaches the width check.
    let mut profile = bare(
        &[(0, "Normal")],
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
    );
    profile.protocol = Protocol::StarPrnt;
    profile.media.width_dots = Some(1200);
    let json = r#"{"schema":1,"root":{"type":"text","content":"x","style":{"align":"right"}}}"#;
    let error = to_ops_with(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &Stub::new(),
    )
    .expect_err("the band is wider than the StarPRNT raster command");
    assert_eq!(error.path(), Some("root"));
    assert!(
        error_reason(&error).contains("a raster band is 1200 dots wide"),
        "{error:?}"
    );
    assert!(error_reason(&error).contains("1024"), "{error:?}");
}

fn star_cell_profile(width: u16) -> Profile {
    let mut profile = bare(
        &[(0, "CP437")],
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
    );
    profile.protocol = Protocol::StarPrnt;
    profile.media.width_dots = Some(width);
    profile.fonts.push(PrinterFont {
        index: 0,
        name: String::from("A"),
        columns: width,
        cell_width: Some(1),
        cell_height: Some(24),
    });
    profile
}

fn shaped(width: u16) -> String {
    format!(
        r#"{{"schema":1,"root":{{"type":"text","content":"مرحبا","style":{{"width":{width},"align":"right"}}}}}}"#
    )
}

#[test]
fn a_star_band_at_the_width_limit_prints() {
    let profile = star_cell_profile(1024);
    let result = to_ops_with(
        &document(&shaped(1024)),
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &Stub::new(),
    );
    assert!(result.is_ok());
}

#[test]
fn a_star_band_over_the_width_limit_names_the_node() {
    let profile = star_cell_profile(1025);
    let error = to_ops_with(
        &document(&shaped(1025)),
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &Stub::new(),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert!(
        error_reason(&error).contains("a raster band is 1032 dots wide"),
        "{error:?}"
    );
    assert!(error_reason(&error).contains("1024"), "{error:?}");
}

#[test]
fn a_wide_star_band_does_not_retry_without_clear_space() {
    // The text and QR mix in one band and the QR reserves 16 dots of clear
    // space in the first pass, so the band is 1,040 dots wide and past the
    // StarPRNT limit. Dropping the clear space would let it fit, but the width
    // is final and the first pass reports it.
    let mut profile = star_cell_profile(1200);
    profile.caps.qr = true;
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"A","style":{"width":940,"flex_shrink":0}},
        {"type":"qr","data":"hi","module":4}]}}"#;
    let error = to_ops_with(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &Stub::new(),
    )
    .expect_err("the full-width band is past the StarPRNT raster limit");
    assert_eq!(error.path(), Some("root.children[1]"));
    assert!(
        error_reason(&error).contains("a raster band is 1040 dots wide"),
        "{error:?}"
    );
    assert!(error_reason(&error).contains("1024"), "{error:?}");
}

#[test]
fn a_wide_escpos_band_is_not_limited() {
    let mut profile = star_cell_profile(1200);
    profile.protocol = Protocol::EscPos;
    let result = to_ops_with(
        &document(&shaped(1200)),
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &Stub::new(),
    );
    assert!(result.is_ok());
}

#[test]
fn raster_mode_checks_the_target_protocol_not_the_drawing_profile() {
    let mut profile = star_cell_profile(1200);
    profile.fonts.clear();
    let json = r#"{"schema":1,"root":{"type":"divider","char":"-"}}"#;
    let error = to_ops_with(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &Stub::new(),
    )
    .unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert!(error_reason(&error).contains("1024"), "{error:?}");
}

#[test]
fn a_nested_wide_star_band_names_the_rightmost_child() {
    let mut profile = bare(
        &[(0, "Normal")],
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
    );
    profile.protocol = Protocol::StarPrnt;
    profile.media.width_dots = Some(1200);
    let json = r#"{"schema":1,"root":{"type":"row","style":{"justify":"end"},"children":[
        {"type":"text","content":"a"},{"type":"text","content":"b"}]}}"#;
    let error = to_ops_with(
        &document(json),
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &Stub::new(),
    )
    .expect_err("the band is wider than the StarPRNT raster command");
    assert_eq!(error.path(), Some("root.children[1]"));
    assert!(error_reason(&error).contains("1024"), "{error:?}");
}
