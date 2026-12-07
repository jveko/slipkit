#![no_main]
use std::sync::OnceLock;

use libfuzzer_sys::fuzz_target;
use slipkit_core::protocol::escpos::decode;

static PROFILES: OnceLock<Vec<slipkit_core::Profile>> = OnceLock::new();

fuzz_target!(|data: &[u8]| {
    let profiles = PROFILES.get_or_init(|| {
        ["generic-80mm", "TM-T88V", "TSP100IV"]
            .iter()
            .filter_map(|id| slipkit_core::profile::by_id(id).ok())
            .collect()
    });
    for printer in profiles {
        let _ = decode(data, printer);
    }
});
