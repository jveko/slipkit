//! Bundled printer profiles.
#![cfg(feature = "builtin-profiles")]

use std::collections::HashSet;

use slipkit_core::Error;
use slipkit_core::model::Font;
use slipkit_core::profile::Cell;
use slipkit_core::profile::{self, Capabilities, Protocol};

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

#[test]
fn cell_metrics_have_defaults_and_overrides() {
    let tm = profile::by_id("TM-T88V").unwrap();
    assert_eq!(
        tm.cell(Font::A),
        Cell {
            width: 12,
            height: 24
        }
    );
    assert_eq!(
        tm.cell(Font::B),
        Cell {
            width: 9,
            height: 17
        }
    );

    let u220 = profile::by_id("TM-U220").unwrap();
    assert_eq!(
        u220.cell(Font::A),
        Cell {
            width: 9,
            height: 24
        }
    );
    assert_eq!(
        u220.cell(Font::B),
        Cell {
            width: 7,
            height: 17
        }
    );

    let mut overridden = tm.clone();
    overridden.fonts[0].cell_width = Some(0);
    overridden.fonts[0].cell_height = Some(0);
    assert_eq!(
        overridden.cell(Font::A),
        Cell {
            width: 12,
            height: 24
        }
    );
}

#[test]
fn derived_cell_widths_and_exceptions_are_pinned() {
    for (id, a, b) in [("CT-S651", 13, 10), ("TM-m30III", 12, 10), ("AF-240", 5, 9)] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(profile.cell(Font::A).width, a, "{id} font A");
        assert_eq!(profile.cell(Font::B).width, b, "{id} font B");
    }
    // Upstream column counts are wrong for these two. They keep the defaults.
    for id in ["NT-80-V-UL", "TSP800"] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(profile.cell(Font::A).width, 12, "{id} font A");
        assert_eq!(profile.cell(Font::B).width, 9, "{id} font B");
    }
}

#[test]
fn line_advance_and_dpi_use_the_profile() {
    let tm = profile::by_id("TM-T88V").unwrap();
    assert_eq!(tm.dpi(), 180);
    assert_eq!(tm.line_advance(Font::A, 1), 30);
    assert_eq!(tm.line_advance(Font::A, 2), 48);
    assert_eq!(tm.line_advance(Font::A, 8), 192);
    assert_eq!(tm.line_advance(Font::A, 0), tm.line_advance(Font::A, 1));

    let u220 = profile::by_id("TM-U220").unwrap();
    assert_eq!(u220.dpi(), 203);
    assert_eq!(u220.line_advance(Font::A, 1), 34);
    assert_eq!(u220.line_advance(Font::B, 1), 34);
}

#[test]
fn capabilities_default_to_eight_and_forty() {
    let caps = Capabilities::default();
    assert_eq!(caps.max_magnification, 8);
    assert_eq!(caps.max_qr_version, 40);
}

#[test]
fn builtin_capabilities_use_the_serde_defaults() {
    for id in ["generic-80mm", "TM-T88V"] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(profile.caps.max_magnification, 8, "{id}");
        assert_eq!(profile.caps.max_qr_version, 40, "{id}");
    }
    let json = r#"{"barcode_a":false,"barcode_b":false,"bit_image_column":false,
        "bit_image_raster":false,"graphics":false,"high_density":false,"qr":false,
        "pdf417":false,"cut_full":false,"cut_partial":false,"pulse_standard":false,
        "pulse_bel":false,"star_commands":false}"#;
    let caps: Capabilities = serde_json::from_str(json).unwrap();
    assert_eq!(caps.max_magnification, 8);
    assert_eq!(caps.max_qr_version, 40);
}

#[test]
fn star_line_advance_is_four_millimeters() {
    let mut profile = profile::by_id("generic-80mm").unwrap();
    profile.protocol = Protocol::StarPrnt;
    profile.fonts[1].cell_height = Some(24);
    assert_eq!(profile.line_advance(Font::A, 1), 32);
    assert_eq!(profile.line_advance(Font::A, 2), 48);
    assert_eq!(profile.line_advance(Font::B, 1), 32);
    assert_eq!(profile.line_advance(Font::B, 2), 48);
    profile.protocol = Protocol::EscPos;
    assert_eq!(profile.line_advance(Font::A, 1), 34);
}

#[test]
fn zero_dpi_falls_back_to_203() {
    let mut profile = profile::by_id("TM-T88V").unwrap();
    profile.media.dpi = Some(0);
    assert_eq!(profile.dpi(), 203);
}

#[test]
fn every_builtin_dpi_fits_motion_units() {
    for profile in profile::builtin().unwrap() {
        let dpi = profile.dpi();
        assert!((1..=255).contains(&dpi), "{} has dpi {dpi}", profile.id);
    }
}
