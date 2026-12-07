//! Bundled printer profiles.
#![cfg(feature = "builtin-profiles")]

use std::collections::HashSet;

use slipkit_core::Error;
use slipkit_core::model::Font;
use slipkit_core::profile::Cell;
use slipkit_core::profile::{self, Capabilities, CodePageSlot, MediaKind, Protocol};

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
    assert!(!caps.tear_bar);
    assert!(!caps.raster_compressed);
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

#[test]
fn star_profiles_are_starprnt() {
    for (
        id,
        width,
        width_mm,
        a,
        b,
        cut_full,
        cut_partial,
        pulse_standard,
        max_magnification,
        max_qr_version,
        tear_bar,
        raster_compressed,
    ) in [
        (
            "TSP100IV", 576, 72.0, 48, 64, false, true, true, 6, 40, false, false,
        ),
        (
            "mC-Print3",
            576,
            72.0,
            48,
            64,
            false,
            true,
            true,
            6,
            40,
            false,
            false,
        ),
        (
            "mPOP", 384, 48.0, 32, 42, true, true, true, 6, 40, false, false,
        ),
        (
            "SM-L200", 384, 48.0, 32, 42, false, false, false, 3, 9, true, true,
        ),
        (
            "SM-L300", 576, 72.0, 48, 64, false, false, false, 6, 40, true, true,
        ),
        (
            "mC-Print2",
            384,
            48.0,
            32,
            42,
            false,
            true,
            true,
            6,
            40,
            false,
            false,
        ),
        (
            "TSP100IV-58",
            384,
            48.0,
            32,
            42,
            false,
            true,
            true,
            6,
            40,
            false,
            false,
        ),
        (
            "mC-Print3-58",
            384,
            48.0,
            32,
            42,
            false,
            true,
            true,
            6,
            40,
            false,
            false,
        ),
        (
            "BSC10II", 576, 72.0, 48, 64, false, true, true, 6, 40, false, false,
        ),
    ] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(profile.protocol, Protocol::StarPrnt, "{id}");
        assert_eq!(profile.media.kind, MediaKind::Roll, "{id}");
        assert_eq!(profile.media.dpi, Some(203), "{id}");
        assert_eq!(profile.media.width_dots, Some(width), "{id}");
        assert_eq!(profile.media.width_mm, Some(width_mm), "{id}");
        assert_eq!(profile.columns(0), Some(a), "{id}");
        assert_eq!(profile.columns(1), Some(b), "{id}");
        assert_eq!(
            profile.cell(Font::A),
            Cell {
                width: 12,
                height: 24
            },
            "{id}"
        );
        assert_eq!(
            profile.cell(Font::B),
            Cell {
                width: 9,
                height: 24
            },
            "{id}"
        );
        assert_eq!(profile.line_advance(Font::A, 1), 32, "{id}");
        assert_eq!(profile.line_advance(Font::A, 2), 48, "{id}");
        let expected = Capabilities {
            barcode_b: true,
            bit_image_raster: true,
            qr: true,
            cut_full,
            cut_partial,
            tear_bar,
            pulse_standard,
            max_magnification,
            max_qr_version,
            raster_compressed,
            ..Capabilities::default()
        };
        assert_eq!(profile.caps, expected, "{id}");

        let expected_pages = [
            (0, "Normal"),
            (1, "CP437"),
            (5, "CP852"),
            (6, "CP860"),
            (7, "CP861"),
            (8, "CP863"),
            (9, "CP865"),
            (10, "CP866"),
            (11, "CP855"),
            (12, "CP857"),
            (13, "CP862"),
            (14, "CP864"),
            (15, "CP737"),
            (17, "CP869"),
            (32, "CP1252"),
            (33, "CP1250"),
            (34, "CP1251"),
        ];
        let expected_pages: Vec<CodePageSlot> = expected_pages
            .into_iter()
            .map(|(slot, name)| CodePageSlot {
                slot,
                name: name.into(),
            })
            .collect();
        assert_eq!(profile.code_pages, expected_pages, "{id}");
    }
}

#[test]
fn star_profile_notes_record_the_assumptions() {
    for (id, width) in [
        (
            "TSP100IV",
            "Assumes the default 72 mm / 576-dot print width (80 mm paper).",
        ),
        (
            "mC-Print3",
            "Assumes the default 72 mm / 576-dot print width (80 mm paper).",
        ),
        (
            "mPOP",
            "Assumes the factory 48 mm / 384-dot print region (58 mm paper, MSW4 = 0).",
        ),
        (
            "SM-L200",
            "Assumes the fixed 48 mm / 384-dot print width (58 mm paper).",
        ),
        (
            "SM-L300",
            "Assumes the 72 mm / 576-dot print width (80 mm paper).",
        ),
        (
            "mC-Print2",
            "Assumes the factory 48 mm / 384-dot print region (58 mm paper, MSW4 = 0).",
        ),
        (
            "TSP100IV-58",
            "Assumes the 58 mm roll paper guide and the 48 mm / 384-dot print width (MSW4 = 48 mm).",
        ),
        (
            "mC-Print3-58",
            "Assumes the optional 58 mm roll paper guide and the 48 mm / 384-dot print width (MSW4 = 48 mm).",
        ),
        (
            "BSC10II",
            "Assumes StarPRNT emulation and the default 72 mm / 576-dot print width (80 mm paper).",
        ),
    ] {
        let profile = profile::by_id(id).unwrap();
        assert!(
            profile
                .notes
                .contains("Assumes the single-byte (SBCS) memory-switch setting."),
            "{id}"
        );
        assert!(profile.notes.contains(width), "{id}");
        if id == "BSC10II" {
            assert!(
                profile.notes.contains(
                    "The BSC10IIU ships with ESC/POS emulation as the default; this profile needs StarPRNT selected."
                ),
                "{id}"
            );
        }
    }
}

#[test]
fn added_star_profiles_display_their_names() {
    for id in ["mC-Print2", "TSP100IV-58", "mC-Print3-58", "BSC10II"] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(profile.name, id, "{id}");
        assert_eq!(profile.vendor, "Star Micronics", "{id}");
        assert_eq!(profile.fonts[0].name, "Font A", "{id}");
        assert_eq!(profile.fonts[1].name, "Font B", "{id}");
    }
}

#[test]
fn star_profile_source_lists_the_documents() {
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/data/profiles/star.json"
    ))
    .unwrap();
    for url in [
        "StarPRNT_cm_en.pdf",
        "starprnt_cm_en.pdf",
        "tsp100iv_spc_en.pdf",
        "mc-print3-2_spc_en.pdf",
        "mpop_spc_en.pdf",
        "sm-l200_hm_en.pdf",
        "sm-l300_hm_en.pdf",
        "mC-Print2%20Spec%20Sheet-02-16-2022.pdf",
        "BSC10II%20UE%20Spec%20Sheet.pdf",
        "Rev 4.20 (model command tables)",
    ] {
        assert!(json.contains(url), "source lacks {url}");
    }
}

/// Code page numbers the SMCS Command Emulator lists for `ESC GS t`.
///
/// Command Emulator on SMCS Information, Jun 18, 2018, section 2, note to
/// `ESC GS t`: "CodePage 437, 932, 858, 852, 860, 861, 863, 865, 866, 855,
/// 857, 862, 864, 737, 869, 874, 1252, 1250 and 1251 are supported."
const EMULATOR_CODE_PAGES: &[u16] = &[
    437, 932, 858, 852, 860, 861, 863, 865, 866, 855, 857, 862, 864, 737, 869, 874, 1252, 1250,
    1251,
];

#[test]
fn star_code_pages_are_listed_by_the_emulator() {
    for profile in slipkit_core::profile::builtin()
        .unwrap()
        .into_iter()
        .filter(|profile| profile.protocol == Protocol::StarPrnt)
    {
        assert_eq!(profile.code_pages[0].slot, 0, "{}", profile.id);
        assert_eq!(profile.code_pages[0].name, "Normal", "{}", profile.id);
        for page in &profile.code_pages[1..] {
            let number: u16 = page
                .name
                .strip_prefix("CP")
                .expect("CP prefix")
                .parse()
                .expect("digits");
            assert!(
                EMULATOR_CODE_PAGES.contains(&number),
                "{}: {}",
                profile.id,
                page.name
            );
        }
    }
}
