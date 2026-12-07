#![no_main]
use std::cell::RefCell;

use base64::Engine as _;
use libfuzzer_sys::fuzz_target;
use slipkit::{Document, Encoder, Painter, RenderMode, profile};
use slipkit_core::model::Dither;
use slipkit_core::protocol::Bitmap;
use slipkit_render::{Point, Size};

thread_local! {
    static PAINTER: RefCell<Option<Painter>> = const { RefCell::new(None) };
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 4 {
        return;
    }
    let width = 1 + u32::from(data[0] % 64);
    let height = 1 + u32::from(data[1] % 64);
    let dither = match data[2] % 4 {
        0 => Dither::Threshold,
        1 => Dither::Atkinson,
        _ => Dither::FloydSteinberg,
    };
    let bytes = &data[3..];
    PAINTER.with(|cell| {
        if cell.borrow().is_none()
            && let Ok(painter) = Painter::new()
        {
            *cell.borrow_mut() = Some(painter);
        }
        if let Some(painter) = cell.borrow().as_ref()
            && let Some(mut bitmap) = Bitmap::new(64, 64)
        {
            let _ = painter.draw_image(
                &mut bitmap,
                bytes,
                Size { width, height },
                dither,
                Point { x: 0, y: 0 },
            );
        }
    });
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    let json = format!(r#"{{"schema":1,"root":{{"type":"image","data":"{encoded}"}}}}"#);
    if let Ok(document) = Document::from_json(&json)
        && let Ok(printer) = profile::by_id("generic-80mm")
    {
        let _ = Encoder::new(&printer)
            .mode(RenderMode::Raster)
            .encode(&document)
            .map(|output| output.bytes);
        let _ = Encoder::new(&printer)
            .mode(RenderMode::Auto)
            .encode(&document)
            .map(|output| output.bytes);
    }
});
