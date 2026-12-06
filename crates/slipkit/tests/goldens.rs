//! Golden snapshots of raster output and of per-brand native output.
//!
//! These build only with the `raster`, `builtin-profiles` and `bundled-font`
//! features. Raster payloads shrink to their size and a short hash, so the
//! snapshots stay readable.

#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

use common::{crop_rows, elided_hexdump, fallback_painter, ops_summary, rasters};
use slipkit::{Document, Painter, Profile, RenderMode, encode_with, profile};
use slipkit_core::protocol::escpos;

/// A 100x50 PNG.
const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAANUlEQVR42u3WsQ0AMAgEsd9/abIANSLIt4DbSw0UCASyDkkTBAKBQCCQ/xFLBIFAIBDIIeQBbG/nCBAJGWAAAAAASUVORK5CYII=";

fn tm_t20iii() -> Profile {
    profile::by_id("TM-T20III").unwrap()
}

fn tsp600() -> Profile {
    profile::by_id("TSP600").unwrap()
}

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

/// A column with a centered title, a divider, a space-between row, an image,
/// a native line after it, a QR code, a barcode, two feeds and a partial cut.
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
            {{"type":"text","content":"Thank you"}},
            {{"type":"qr","data":"hi"}},
            {{"type":"barcode","kind":"code128","data":"ABC"}},
            {{"type":"feed","lines":2}},
            {{"type":"cut","mode":"partial"}}
        ]}}}}"#
    )
}

/// One row with Arabic, CJK, a QR code and a barcode.
///
/// The shaped line ends with a blank line, so the last band's reserved bottom
/// lies below its ink and the document ends with a trailing feed.
fn page_fixture() -> String {
    r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
        {"type":"text","content":"漢字"},
        {"type":"text","content":"مرحبا\n"},
        {"type":"qr","data":"hi","module":1},
        {"type":"barcode","kind":"code128","data":"A","height":20,"hri":"none"}
    ]}}"#
        .to_string()
}

#[test]
fn raster_golden_is_shared_by_the_equal_media_brands() {
    let painter = Painter::new().expect("the bundled font loads");
    let document = document(&fixture());
    let t20 = tm_t20iii();
    let tsp = tsp600();
    let bytes = encode_with(&document, &t20, RenderMode::Raster, &painter).unwrap();
    let tsp_bytes = encode_with(&document, &tsp, RenderMode::Raster, &painter).unwrap();
    assert_eq!(bytes, tsp_bytes, "equal media print the same bytes");

    let ops = escpos::decode(&bytes, &t20);

    insta::assert_snapshot!("raster_brand_pair_ops", ops_summary(&ops));
    insta::assert_snapshot!(
        "raster_brand_pair_bytes",
        elided_hexdump(&bytes, &rasters(&ops))
    );
}

#[test]
fn raster_page_grid_is_one_inked_row() {
    let painter = fallback_painter();
    let document = document(&page_fixture());
    let t20 = tm_t20iii();
    let tsp = tsp600();
    let bytes = encode_with(&document, &t20, RenderMode::Raster, &painter).unwrap();
    let tsp_bytes = encode_with(&document, &tsp, RenderMode::Raster, &painter).unwrap();
    assert_eq!(bytes, tsp_bytes, "equal media print the same bytes");

    let ops = escpos::decode(&bytes, &t20);
    let page = slipkit_render::render_with(&painter, &ops, &t20).unwrap();

    insta::assert_snapshot!("raster_brand_pair_page", crop_rows(&page));
    insta::assert_snapshot!("raster_brand_pair_page_ops", ops_summary(&ops));
    insta::assert_snapshot!(
        "raster_brand_pair_page_bytes",
        elided_hexdump(&bytes, &rasters(&ops))
    );
}

#[test]
fn auto_goldens_are_taken_per_brand() {
    let painter = Painter::new().expect("the bundled font loads");
    let document = document(&fixture());
    let t20 = tm_t20iii();
    let tsp = tsp600();
    let t20_bytes = encode_with(&document, &t20, RenderMode::Auto, &painter).unwrap();
    let tsp_bytes = encode_with(&document, &tsp, RenderMode::Auto, &painter).unwrap();
    assert_ne!(t20_bytes, tsp_bytes, "the native grid differs");

    let t20_ops = escpos::decode(&t20_bytes, &t20);
    let tsp_ops = escpos::decode(&tsp_bytes, &tsp);

    insta::assert_snapshot!("auto_tm_t20iii_ops", ops_summary(&t20_ops));
    insta::assert_snapshot!(
        "auto_tm_t20iii_bytes",
        elided_hexdump(&t20_bytes, &rasters(&t20_ops))
    );
    insta::assert_snapshot!("auto_tm_tsp600_ops", ops_summary(&tsp_ops));
    insta::assert_snapshot!(
        "auto_tm_tsp600_bytes",
        elided_hexdump(&tsp_bytes, &rasters(&tsp_ops))
    );
}
