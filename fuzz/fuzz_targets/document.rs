#![no_main]
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use slipkit::{Document, Encoder, RenderMode, profile};

static PROFILES: OnceLock<Vec<slipkit::Profile>> = OnceLock::new();

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let Ok(document) = Document::from_json(&text) else {
        return;
    };
    let profiles = PROFILES.get_or_init(|| {
        ["generic-80mm", "TM-T88V", "TSP100IV"]
            .iter()
            .filter_map(|id| profile::by_id(id).ok())
            .collect()
    });
    for printer in profiles {
        for mode in [RenderMode::Auto, RenderMode::Raster, RenderMode::Native] {
            let _ = Encoder::new(printer)
                .mode(mode)
                .encode(&document)
                .map(|output| output.bytes);
        }
    }
});
