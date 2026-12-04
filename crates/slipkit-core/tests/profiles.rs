//! Bundled printer profiles.
#![cfg(feature = "builtin-profiles")]

use std::collections::HashSet;

use slipkit_core::Error;
use slipkit_core::profile::{self, Protocol};

#[test]
fn bundled_profiles_load_with_unique_ids() {
    let profiles = profile::builtin().expect("bundled data parses");
    assert!(profiles.len() >= 52, "got {}", profiles.len());

    let mut ids = HashSet::new();
    for profile in &profiles {
        assert!(
            ids.insert(profile.id.as_str()),
            "duplicate id {}",
            profile.id
        );
    }
}

#[test]
fn generic_profiles_are_conservative() {
    let wide = profile::by_id("generic-80mm").unwrap();
    assert_eq!(wide.protocol, Protocol::EscPos);
    assert_eq!(wide.media.width_dots, Some(576));
    assert_eq!(wide.columns(0), Some(48));
    assert!(!wide.caps.qr && !wide.caps.barcode_a && !wide.caps.barcode_b);
    assert!(wide.caps.bit_image_raster);

    let narrow = profile::by_id("generic-58mm").unwrap();
    assert_eq!(narrow.media.width_dots, Some(384));
    assert!(!narrow.caps.cut_partial && !narrow.caps.cut_full);
}

#[test]
fn escpos_database_profile_is_converted() {
    let profile = profile::by_id("TM-T88V").unwrap();
    assert_eq!(profile.vendor, "Epson");
    assert_eq!(profile.media.dpi, Some(180));
    assert_eq!(profile.media.width_dots, Some(512));
    assert_eq!(profile.columns(0), Some(42));
    assert_eq!(profile.columns(1), Some(56));
    assert!(profile.caps.qr && profile.caps.cut_partial);
    assert_eq!(profile.code_pages[0].slot, 0);
    assert_eq!(profile.code_pages[0].name, "CP437");
    assert!(
        profile.code_pages.iter().all(|page| page.name != "Unknown"),
        "unknown code pages are dropped"
    );
}

#[test]
fn unknown_media_values_become_none() {
    let profiles = profile::builtin().unwrap();
    assert!(
        profiles
            .iter()
            .any(|profile| profile.media.width_dots.is_none()),
        "escpos-printer-db has profiles with unknown widths"
    );
}

#[test]
fn unknown_profile_is_an_error() {
    assert!(matches!(
        profile::by_id("no-such-printer"),
        Err(Error::UnknownProfile(id)) if id == "no-such-printer"
    ));
}
