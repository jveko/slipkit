//! Reports of raster bands and silent substitutions.

#![cfg(feature = "builtin-profiles")]

use core::cell::Cell;

use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle, display_width};
use slipkit_core::model::CutMode;
use slipkit_core::profile::{self, Profile};
use slipkit_core::protocol::Bitmap;
use slipkit_core::raster::{BandImage, RasterError, Rasterize};
use slipkit_core::{Document, Options, RenderMode, Report, SubstitutionKind, lower};

fn tm_t88v() -> Profile {
    profile::by_id("TM-T88V").unwrap()
}

fn document(json: &str) -> Document {
    Document::from_json(json).unwrap()
}

/// A 100x50 PNG with a height, so an image reaches the band scan.
const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAANUlEQVR42u3WsQ0AMAgEsd9/abIANSLIt4DbSw0UCASyDkkTBAKBQCCQ/xFLBIFAIBDIIeQBbG/nCBAJGWAAAAAASUVORK5CYII=";

struct Marker {
    draws: Cell<usize>,
}

impl Marker {
    fn new() -> Self {
        Self {
            draws: Cell::new(0),
        }
    }
}

impl TextMeasure for Marker {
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

impl Rasterize for Marker {
    fn draw(&self, _profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        self.draws.set(self.draws.get() + 1);
        Ok(Bitmap::new(band.width, band.height).expect("band size"))
    }
}

#[test]
fn a_native_document_reports_nothing() {
    for json in [
        r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#,
        r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC"}}"#,
    ] {
        let document = document(json);
        let lowered = lower(&document, &tm_t88v(), &Options::default(), None).unwrap();
        assert_eq!(lowered.report, Report::default(), "{json}");
    }
}

#[test]
fn an_image_band_is_reported_with_its_node_and_size() {
    let json = format!(r#"{{"schema":1,"root":{{"type":"image","data":"{LOGO}"}}}}"#);
    let document = document(&json);
    let lowered = lower(
        &document,
        &tm_t88v(),
        &Options::default(),
        Some(&Marker::new()),
    )
    .unwrap();
    assert_eq!(lowered.report.raster_bands.len(), 1);
    let band = &lowered.report.raster_bands[0];
    assert_eq!(band.nodes, ["root"]);
    assert_eq!(band.top, 0);
    assert_eq!(band.height, 50);
    assert_eq!(band.reason, "an image needs raster output");
    assert_eq!(band.bitmap_bytes, 650);
}

#[test]
fn raster_mode_reports_every_content_band() {
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#);
    let options = Options::default().mode(RenderMode::Raster);
    let lowered = lower(&document, &tm_t88v(), &options, Some(&Marker::new())).unwrap();
    assert_eq!(lowered.report.raster_bands.len(), 1);
    assert_eq!(
        lowered.report.raster_bands[0].reason,
        "the render mode draws every band"
    );
    assert!(lowered.report.raster_bands[0].bitmap_bytes > 0);
}

#[test]
fn a_band_top_is_where_the_bitmap_prints() {
    // The row bottom-aligns a padded column: the text band advances the cursor
    // to 75 while the image's layout top is 60, so the bitmap starts at 75.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"row","style":{{"align_items":"end"}},"children":[
                {{"type":"text","content":"A"}},
                {{"type":"column","style":{{"padding":15}},"children":[
                    {{"type":"text","content":"B"}}]}}]}},
            {{"type":"image","data":"{LOGO}"}}]}}}}"#
    );
    let document = document(&json);
    let laid = slipkit_core::layout::layout(&document, &tm_t88v());
    assert_eq!(laid.leaves.last().unwrap().y, 60, "the image's layout top");
    let lowered = lower(
        &document,
        &tm_t88v(),
        &Options::default(),
        Some(&Marker::new()),
    )
    .unwrap();
    let band = &lowered.report.raster_bands[0];
    assert_eq!(band.nodes, ["root.children[1]"]);
    assert_eq!(band.top, 75);
    assert_eq!(band.height, 50);
    assert_eq!(band.bitmap_bytes, 650);
}

#[test]
fn a_zero_ink_band_adds_no_entry() {
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":""},{"type":"text","content":"x"}]}}"#;
    let document = document(json);
    let options = Options::default().mode(RenderMode::Raster);
    let marker = Marker::new();
    let lowered = lower(&document, &tm_t88v(), &options, Some(&marker)).unwrap();
    assert_eq!(lowered.report.raster_bands.len(), 1);
    assert_eq!(marker.draws.get(), 1);
}

#[test]
fn clear_space_kept_by_the_first_pass_is_not_reported() {
    // The row from lower.rs `a_row_with_enough_room_keeps_its_margin` succeeds
    // with the quiet margins, so no pass drops them.
    let json = r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"A"},
        {"type":"qr","data":"hi","module":1}]}}"#;
    let document = document(json);
    let profile = profile::by_id("POS-5890").unwrap();
    let lowered = lower(
        &document,
        &profile,
        &Options::default(),
        Some(&Marker::new()),
    )
    .unwrap();
    assert!(
        !lowered
            .report
            .substitutions
            .iter()
            .any(|substitution| matches!(substitution.kind, SubstitutionKind::ClearSpaceDropped)),
        "{:?}",
        lowered.report.substitutions
    );
}

#[test]
fn a_shaped_row_reports_thinning_before_clear_space() {
    // POS-5890, the fixture from lower.rs `a_shaped_row_prints_via_pass_three`.
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"row","style":{"gap":8},"children":[
            {"type":"qr","data":"hi","module":6},
            {"type":"barcode","kind":"code128","data":"ABCDEFGH"}]}]}}"#;
    let document = document(json);
    let lowered = lower(
        &document,
        &profile::by_id("POS-5890").unwrap(),
        &Options::default(),
        Some(&Marker::new()),
    )
    .unwrap();
    let kinds: Vec<&SubstitutionKind> = lowered
        .report
        .substitutions
        .iter()
        .map(|s| &s.kind)
        .collect();
    assert!(
        matches!(
            kinds.first(),
            Some(SubstitutionKind::BarcodeModule {
                requested: 3,
                printed: 2
            })
        ),
        "{kinds:?}"
    );
    assert!(
        kinds
            .iter()
            .any(|kind| matches!(kind, SubstitutionKind::ClearSpaceDropped)),
        "{kinds:?}"
    );
    assert_eq!(
        lowered.report.raster_bands.len(),
        2,
        "the shaped text and the two-code row"
    );
    assert_eq!(lowered.report.raster_bands[0].nodes, ["root.children[0]"]);
    // The band's members sort by top edge: the barcode starts at 34, the QR at
    // 58 because of its clear-space margins.
    assert_eq!(
        lowered.report.raster_bands[1].nodes,
        [
            "root.children[1].children[1]",
            "root.children[1].children[0]"
        ]
    );
}

#[test]
fn cut_and_drawer_substitutions_are_reported_in_order() {
    // generic-58mm has no cutter and no drawer pulse.
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},{"type":"cut"},{"type":"drawer"}]}}"#;
    let document = document(json);
    let lowered = lower(
        &document,
        &profile::by_id("generic-58mm").unwrap(),
        &Options::default(),
        None,
    )
    .unwrap();
    let kinds: Vec<&SubstitutionKind> = lowered
        .report
        .substitutions
        .iter()
        .map(|s| &s.kind)
        .collect();
    assert_eq!(kinds.len(), 2, "{kinds:?}");
    assert!(
        matches!(kinds[0], SubstitutionKind::CutAsFeed { lines: 4 }),
        "{kinds:?}"
    );
    assert!(
        matches!(kinds[1], SubstitutionKind::DrawerDropped),
        "{kinds:?}"
    );
}

#[test]
fn every_cut_substitution_kind_is_reported() {
    let full_doc = document(r#"{"schema":1,"root":{"type":"cut","mode":"full"}}"#);
    let full = lower(
        &full_doc,
        &profile::by_id("TSP100IV").unwrap(),
        &Options::default(),
        None,
    )
    .unwrap();
    assert_eq!(full.report.substitutions.len(), 1);
    assert!(
        matches!(
            full.report.substitutions[0].kind,
            SubstitutionKind::CutMode {
                requested: CutMode::Full,
                printed: CutMode::Partial
            }
        ),
        "{:?}",
        full.report.substitutions
    );

    let tear_doc = document(r#"{"schema":1,"root":{"type":"cut"}}"#);
    let tear = lower(
        &tear_doc,
        &profile::by_id("SM-L200").unwrap(),
        &Options::default(),
        None,
    )
    .unwrap();
    assert_eq!(tear.report.substitutions.len(), 1);
    assert!(matches!(
        tear.report.substitutions[0].kind,
        SubstitutionKind::CutAsTearOff
    ));
}

#[test]
fn a_supported_cut_reports_nothing() {
    // TSP100IV cuts partially, the default mode, so nothing is substituted.
    let document = document(r#"{"schema":1,"root":{"type":"cut"}}"#);
    let lowered = lower(
        &document,
        &profile::by_id("TSP100IV").unwrap(),
        &Options::default(),
        None,
    )
    .unwrap();
    assert!(
        lowered.report.substitutions.is_empty(),
        "{:?}",
        lowered.report.substitutions
    );
}

#[test]
fn a_pulsing_drawer_reports_nothing() {
    let document = document(r#"{"schema":1,"root":{"type":"drawer"}}"#);
    let lowered = lower(&document, &tm_t88v(), &Options::default(), None).unwrap();
    assert!(
        lowered.report.substitutions.is_empty(),
        "{:?}",
        lowered.report.substitutions
    );
}

#[test]
fn the_report_is_deterministic() {
    let image = format!(r#"{{"schema":1,"root":{{"type":"image","data":"{LOGO}"}}}}"#);
    let mixed = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"row","style":{"gap":8},"children":[
            {"type":"qr","data":"hi","module":6},
            {"type":"barcode","kind":"code128","data":"ABCDEFGH"}]},
        {"type":"cut"}]}}"#;
    for (json, profile) in [
        (image.as_str(), tm_t88v()),
        (mixed, profile::by_id("POS-5890").unwrap()),
    ] {
        let document = document(json);
        let first = lower(
            &document,
            &profile,
            &Options::default(),
            Some(&Marker::new()),
        )
        .unwrap();
        let second = lower(
            &document,
            &profile,
            &Options::default(),
            Some(&Marker::new()),
        )
        .unwrap();
        assert_eq!(first.report, second.report);
    }
}

#[test]
fn the_pos_report_serializes() {
    // Raster bands, barcode thinning, dropped clear space, a clipped text and
    // a cut as a feed.
    let json = r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"ร้าน"},
        {"type":"row","style":{"gap":8},"children":[
            {"type":"qr","data":"hi","module":6},
            {"type":"barcode","kind":"code128","data":"ABCDEFGH"}]},
        {"type":"text","content":"Kopi Senja Special","style":{"width":"12ch","overflow":"clip"}},
        {"type":"cut"}]}}"#;
    let document = document(json);
    let profile = profile::by_id("POS-5890").unwrap();
    let lowered = lower(
        &document,
        &profile,
        &Options::default(),
        Some(&Marker::new()),
    )
    .unwrap();
    insta::assert_snapshot!(serde_json::to_string_pretty(&lowered.report).unwrap());
}

#[test]
fn the_generic_report_serializes() {
    // generic-58mm has no cutter and no drawer pulse. POS-5890 can pulse, and
    // generic-58mm has no native barcode or QR, so no one profile produces all
    // substitution kinds. The image adds a raster band.
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
        {{"type":"text","content":"Hi"}},{{"type":"image","data":"{LOGO}"}},
        {{"type":"cut"}},{{"type":"drawer"}}]}}}}"#
    );
    let document = document(&json);
    let profile = profile::by_id("generic-58mm").unwrap();
    let lowered = lower(
        &document,
        &profile,
        &Options::default(),
        Some(&Marker::new()),
    )
    .unwrap();
    insta::assert_snapshot!(serde_json::to_string_pretty(&lowered.report).unwrap());
}
