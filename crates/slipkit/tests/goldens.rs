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

use common::{
    crop_rows, elided_hexdump, elided_hexdump_with_header, fallback_painter, ops_summary, rasters,
    star_hexdump,
};
use slipkit::{Document, Encoder, Painter, Profile, RenderMode, profile};
use slipkit_core::protocol::{Bitmap, escpos};
use slipkit_core::{Options, to_ops_with};
use slipkit_render::Rasterizer;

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
    let bytes = Encoder::new(&t20)
        .painter(&painter)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap()
        .bytes;
    let tsp_bytes = Encoder::new(&tsp)
        .painter(&painter)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap()
        .bytes;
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
    let bytes = Encoder::new(&t20)
        .painter(&painter)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap()
        .bytes;
    let tsp_bytes = Encoder::new(&tsp)
        .painter(&painter)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap()
        .bytes;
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
    let t20_bytes = Encoder::new(&t20)
        .painter(&painter)
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;
    let tsp_bytes = Encoder::new(&tsp)
        .painter(&painter)
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;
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

fn tsp100iv() -> Profile {
    profile::by_id("TSP100IV").unwrap()
}

fn sm_l200() -> Profile {
    profile::by_id("SM-L200").unwrap()
}

/// A column with a centered title, a divider, a euro price, a space-between
/// row, an image, a QR code, a barcode, two feeds and a partial cut.
fn star_fixture() -> String {
    format!(
        r#"{{"schema":1,"root":{{"type":"column","style":{{"gap":8}},"children":[
            {{"type":"text","content":"KOPI SENJA","style":{{"size":[2,2],"bold":true,"align":"center"}}}},
            {{"type":"divider","char":"="}},
            {{"type":"text","content":"Total: € 5.000"}},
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

/// A size 4 line and a 300-byte QR code at ECC L, module 5 (version 11,
/// 305 dots), both beyond SM-L200 native commands.
fn sm_l200_fallback_fixture() -> String {
    let payload = "x".repeat(300);
    format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[
            {{"type":"text","content":"BIG","style":{{"size":[4,4]}}}},
            {{"type":"qr","data":"{payload}","module":5,"ecc":"l"}}
        ]}}}}"#
    )
}

/// The StarPRNT `ESC GS S 1` raster header before the packed rows.
fn star_header(bitmap: &Bitmap) -> Vec<u8> {
    let [width_low, width_high] = (bitmap.width() / 8).to_le_bytes();
    let [height_low, height_high] = bitmap.height().to_le_bytes();
    vec![
        0x1B,
        0x1D,
        0x53,
        0x01,
        width_low,
        width_high,
        height_low,
        height_high,
        0x00,
    ]
}

#[test]
fn star_auto_goldens() {
    let painter = fallback_painter();
    let document = document(&star_fixture());
    let tsp = tsp100iv();
    let ops = to_ops_with(
        &document,
        &tsp,
        &Options::default().mode(RenderMode::Auto),
        &Rasterizer::new(&painter),
    )
    .unwrap();
    let bytes = Encoder::new(&tsp)
        .painter(&painter)
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;

    insta::assert_snapshot!("star_auto_tsp100iv_ops", ops_summary(&ops));
    insta::assert_snapshot!(
        "star_auto_tsp100iv_bytes",
        elided_hexdump_with_header(&bytes, &rasters(&ops), star_header)
    );
}

#[test]
fn star_raster_golden() {
    let painter = fallback_painter();
    let document = document(&star_fixture());
    let tsp = tsp100iv();
    let ops = to_ops_with(
        &document,
        &tsp,
        &Options::default().mode(RenderMode::Raster),
        &Rasterizer::new(&painter),
    )
    .unwrap();
    let bytes = Encoder::new(&tsp)
        .painter(&painter)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap()
        .bytes;

    insta::assert_snapshot!("star_raster_tsp100iv_ops", ops_summary(&ops));
    insta::assert_snapshot!(
        "star_raster_tsp100iv_bytes",
        elided_hexdump_with_header(&bytes, &rasters(&ops), star_header)
    );
}

#[test]
fn star_sm_l200_fallback_golden() {
    let painter = fallback_painter();
    let document = document(&sm_l200_fallback_fixture());
    let sm = sm_l200();
    let ops = to_ops_with(
        &document,
        &sm,
        &Options::default().mode(RenderMode::Auto),
        &Rasterizer::new(&painter),
    )
    .unwrap();
    let bytes = Encoder::new(&sm)
        .painter(&painter)
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;

    insta::assert_snapshot!("star_sm_l200_fallback_ops", ops_summary(&ops));
    insta::assert_snapshot!(
        "star_sm_l200_fallback_bytes",
        star_hexdump(&bytes, &rasters(&ops))
    );
}

#[test]
fn star_preview_pages() {
    let painter = fallback_painter();
    let star = document(&star_fixture());
    let tsp = tsp100iv();
    for mode in [RenderMode::Auto, RenderMode::Raster] {
        let bytes = Encoder::new(&tsp)
            .painter(&painter)
            .mode(mode)
            .encode(&star)
            .unwrap()
            .bytes;
        let ops = slipkit_core::protocol::starprnt::decode(&bytes, &tsp);
        if mode == RenderMode::Auto {
            insta::assert_snapshot!("star_auto_tsp100iv_decoded", ops_summary(&ops));
        }
        let page = slipkit_render::render_with(&painter, &ops, &tsp).unwrap();
        match mode {
            RenderMode::Auto => {
                insta::assert_snapshot!("star_auto_tsp100iv_page", crop_rows(&page))
            }
            _ => insta::assert_snapshot!("star_raster_tsp100iv_page", crop_rows(&page)),
        }
    }
    let fallback = sm_l200_fallback_fixture();
    let sm = sm_l200();
    let bytes = Encoder::new(&sm)
        .painter(&painter)
        .mode(RenderMode::Auto)
        .encode(&document(&fallback))
        .unwrap()
        .bytes;
    let ops = slipkit_core::protocol::starprnt::decode(&bytes, &sm);
    let page = slipkit_render::render_with(&painter, &ops, &sm).unwrap();
    insta::assert_snapshot!("star_sm_l200_fallback_page", crop_rows(&page));
}
