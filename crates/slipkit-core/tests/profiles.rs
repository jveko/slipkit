//! Bundled printer profiles.
#![cfg(feature = "builtin-profiles")]

use std::collections::HashSet;

use slipkit_core::Error;
use slipkit_core::Profile;
use slipkit_core::model::Font;
use slipkit_core::profile::Cell;
use slipkit_core::profile::{self, Capabilities, CodePageSlot, MediaKind, Protocol};

#[test]
fn bundled_profiles_load_with_unique_ids() {
    let profiles = profile::builtin().expect("bundled data parses");
    assert!(profiles.len() >= 52, "got {}", profiles.len());

    let mut ids = HashSet::new();
    for profile in profiles {
        assert!(
            ids.insert(profile.id.as_str()),
            "duplicate id {}",
            profile.id
        );
    }
}

#[test]
fn builtin_parses_once_and_returns_one_slice() {
    let first = profile::builtin().unwrap();
    let second = profile::builtin().unwrap();
    assert_eq!(first.as_ptr(), second.as_ptr());
    assert!(first.len() >= 61);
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
fn partial_only_profiles_have_no_full_cut() {
    for id in ["TM-T88II", "TM-T88III", "ITPP047"] {
        let profile = profile::by_id(id).unwrap();
        assert!(!profile.caps.cut_full, "{id}");
        assert!(profile.caps.cut_partial, "{id}");
    }
    for (id, full, partial) in [
        ("P822D", true, true),
        ("RP326", true, true),
        ("RP332", true, false),
    ] {
        let profile = profile::by_id(id).unwrap();
        assert_eq!(
            (profile.caps.cut_full, profile.caps.cut_partial),
            (full, partial),
            "{id}"
        );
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
    assert!(!caps.cut_feeds_to_cutter);
}

#[test]
fn a_generic_profile_does_not_feed_to_the_cutter() {
    assert!(
        !profile::generic(576, Protocol::EscPos)
            .unwrap()
            .caps
            .cut_feeds_to_cutter
    );
}

#[test]
fn only_the_sourced_profiles_feed_to_the_cutter() {
    let expected: std::collections::BTreeSet<&str> = [
        "TM-L90",
        "TM-P80",
        "TM-P80-42col",
        "TM-T20II",
        "TM-T20II-42col",
        "TM-T20III",
        "TM-T70",
        "TM-T70-SA",
        "TM-T70II",
        "TM-T70II-CH",
        "TM-T70II-CH-58mm",
        "TM-T70II-SA",
        "TM-T88II",
        "TM-T88III",
        "TM-T88IV",
        "TM-T88IV-SA",
        "TM-T88V",
        "TM-U220B",
        "TM-m30III",
        "CT-S651",
        "TSP600",
        "TSP800",
        "TUP500",
        "RP-F10-58mm",
        "RP-F10-80mm",
        "T-1",
        "TH230",
        "TH230Plus",
        "ITPP047",
    ]
    .into_iter()
    .collect();
    let actual: std::collections::BTreeSet<&str> = profile::builtin()
        .unwrap()
        .iter()
        .filter(|p| p.caps.cut_feeds_to_cutter)
        .map(|p| p.id.as_str())
        .collect();
    assert_eq!(actual, expected);
    for id in [
        "default",
        "safe",
        "generic-58mm",
        "generic-80mm",
        "SRP-S300",
    ] {
        assert!(
            !profile::by_id(id).unwrap().caps.cut_feeds_to_cutter,
            "{id}"
        );
    }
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
        .iter()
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

#[test]
fn find_matches_case_spaces_punctuation_and_the_vendor() {
    for name in [
        "TM-T88V",
        "tm-t88v",
        "TM T88V",
        "EPSON TM-T88V",
        "Epson™ TM-T88V",
    ] {
        assert_eq!(profile::find(name).unwrap().id, "TM-T88V", "{name}");
    }
    for name in ["TM-T88VI", "tm-t88vii", "EPSON TM-T88VI"] {
        assert_eq!(profile::find(name).unwrap().id, "TM-T88V", "{name}");
    }
    assert_eq!(profile::find("TM-m30II").unwrap().id, "TM-m30III");
    assert_eq!(profile::find("TH230Plus").unwrap().id, "TH230Plus");
}

#[test]
fn find_rejects_empty_prefix_and_longer_queries() {
    for name in ["", "   ---", "tm-t88", "TM-T88VX", "XP-80C"] {
        assert!(
            matches!(profile::find(name), Err(Error::UnknownProfile(_))),
            "{name}"
        );
    }
}

#[test]
fn find_reports_the_known_collisions() {
    for name in ["RP-F10", "TH230", "TH230+"] {
        match profile::find(name) {
            Err(Error::AmbiguousProfile { candidates, .. }) => {
                assert_eq!(candidates.len(), 2, "{name}: {candidates:?}");
            }
            other => panic!("{name}: expected ambiguity, got {other:?}"),
        }
    }
    let error = profile::find("TH230").unwrap_err();
    assert_eq!(
        error.to_string(),
        "printer model `TH230` matches several profiles: TH230, TH230Plus"
    );
    assert_eq!(error.path(), None);
    assert_eq!(profile::by_id("TH230").unwrap().id, "TH230");
}

/// The normalized form `find` compares against.
fn normalized(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[test]
fn every_identity_resolves_and_only_known_keys_collide() {
    use std::collections::{HashMap, HashSet};

    let profiles = profile::builtin().unwrap();
    let mut owners: HashMap<String, HashSet<&str>> = HashMap::new();
    for profile in profiles {
        let mut keys = vec![profile.id.as_str(), profile.name.as_str()];
        keys.extend(profile.aliases.iter().map(String::as_str));
        for key in keys {
            owners
                .entry(normalized(key))
                .or_default()
                .insert(profile.id.as_str());
        }
    }

    let mut ambiguous: Vec<&str> = profiles
        .iter()
        .flat_map(|profile| {
            let mut keys = vec![profile.id.as_str(), profile.name.as_str()];
            keys.extend(profile.aliases.iter().map(String::as_str));
            keys
        })
        .filter(|key| owners[&normalized(key)].len() > 1)
        .collect();
    ambiguous.sort_unstable();
    ambiguous.dedup();
    assert_eq!(ambiguous, ["RP-F10", "TH230", "TH230+"]);

    for profile in profiles {
        let mut keys = vec![profile.id.as_str(), profile.name.as_str()];
        keys.extend(profile.aliases.iter().map(String::as_str));
        for key in keys {
            let expected = &owners[&normalized(key)];
            match profile::find(key) {
                Ok(found) if expected.len() == 1 => {
                    assert_eq!(found.id, *expected.iter().next().unwrap(), "{key}");
                }
                Err(Error::AmbiguousProfile { candidates, .. }) if expected.len() > 1 => {
                    let mut found = candidates;
                    found.sort();
                    let mut expected: Vec<&str> = expected.iter().copied().collect();
                    expected.sort_unstable();
                    assert_eq!(found, expected, "{key}");
                }
                other => panic!("{key}: expected {expected:?}, got {other:?}"),
            }
        }
    }

    assert_eq!(profile::find("TH230Plus").unwrap().id, "TH230Plus");
}

#[test]
fn generic_profiles_have_the_right_geometry() {
    let wide = profile::generic(576, Protocol::EscPos).unwrap();
    assert_eq!(wide.id, "generic-576dot-escpos");
    assert_eq!(wide.media.width_dots, Some(576));
    assert_eq!(wide.columns(0), Some(48));
    assert_eq!(wide.code_pages[0].slot, 0);
    assert!(wide.caps.bit_image_raster);
    let star = profile::generic(384, Protocol::StarPrnt).unwrap();
    assert_eq!(star.code_pages[0].slot, 1);
    assert!(matches!(profile::generic(0, Protocol::EscPos),
        Err(Error::Invalid { ref path, .. }) if path == "media.width_dots"));
}

fn profile_json(dpi: u16, width_dots: u16, protocol: &str) -> String {
    format!(
        r#"{{"id":"x","name":"X","vendor":"X","protocol":"{protocol}",
        "media":{{"kind":"roll","dpi":{dpi},"width_dots":{width_dots}}},
        "fonts":[],"code_pages":[],
        "caps":{{"barcode_a":false,"barcode_b":false,"bit_image_column":false,
        "bit_image_raster":true,"graphics":false,"high_density":false,"qr":false,
        "pdf417":false,"cut_full":false,"cut_partial":false,"pulse_standard":false,
        "pulse_bel":false,"star_commands":false}}}}"#
    )
}

#[test]
fn profile_validation_names_the_failing_path() {
    for (json, path) in [
        (profile_json(300, 576, "escpos"), "media.dpi"),
        (profile_json(180, 576, "starprnt"), "media.dpi"),
        (profile_json(203, 0, "escpos"), "media.width_dots"),
    ] {
        let error = Profile::from_json(&json).unwrap_err();
        assert_eq!(error.path(), Some(path), "{json}");
    }
    assert!(Profile::from_json(&profile_json(0, 576, "escpos")).is_ok());
}

#[test]
fn every_bundled_profile_validates() {
    for profile in profile::builtin().unwrap() {
        profile.validate().unwrap();
    }
}

#[test]
fn an_unknown_profile_field_is_json_error() {
    let json = profile_json(203, 576, "escpos").replace("\"id\":\"x\"", "\"id\":\"x\",\"nope\":1");
    assert!(matches!(Profile::from_json(&json), Err(Error::Json(_))));
}

#[test]
fn zero_dpi_counts_as_unset() {
    let profile = Profile::from_json(&profile_json(0, 576, "starprnt")).unwrap();
    assert_eq!(profile.dpi(), 203);
    assert!(profile.validate().is_ok());
}

#[test]
fn star_profile_rejects_other_dpi() {
    let error = Profile::from_json(&profile_json(180, 576, "starprnt")).unwrap_err();
    assert_eq!(error.path(), Some("media.dpi"));
}

#[test]
fn generic_profiles_name_the_printer_and_paper() {
    let wide = profile::generic(576, Protocol::EscPos).unwrap();
    assert_eq!(wide.name, "Generic 576-dot ESC/POS");
    assert_eq!(wide.vendor, "Generic");
    assert_eq!(
        wide.notes,
        "Conservative capabilities for a printer without bundled data."
    );
    assert_eq!(wide.media.kind, MediaKind::Roll);
    assert_eq!(
        serde_json::to_value(&wide).unwrap()["media"]["kind"],
        "roll"
    );
    assert_eq!(wide.media.dpi, Some(203));
    assert_eq!(wide.media.width_mm, None);
    assert!(wide.aliases.is_empty());
    let star = profile::generic(384, Protocol::StarPrnt).unwrap();
    assert_eq!(star.id, "generic-384dot-starprnt");
    assert_eq!(star.name, "Generic 384-dot StarPRNT");
}

#[test]
fn generic_fonts_and_code_pages_are_minimal() {
    let wide = profile::generic(576, Protocol::EscPos).unwrap();
    assert_eq!(wide.columns(1), Some(64));
    assert_eq!(wide.fonts.len(), 2);
    assert_eq!(wide.fonts[0].name, "Font A");
    assert_eq!(wide.fonts[1].name, "Font B");
    for font in &wide.fonts {
        assert_eq!(font.cell_width, None);
        assert_eq!(font.cell_height, None);
    }
    assert_eq!(
        wide.caps,
        Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        }
    );
    assert_eq!(wide.code_pages.len(), 1);
    assert_eq!(wide.code_pages[0].name, "CP437");
    wide.validate().unwrap();
    let narrow = profile::generic(6, Protocol::EscPos).unwrap();
    assert_eq!(narrow.columns(0), Some(1));
    assert_eq!(narrow.columns(1), Some(1));
    narrow.validate().unwrap();
}

#[test]
fn profile_validation_accepts_dpi_255() {
    assert!(Profile::from_json(&profile_json(255, 576, "escpos")).is_ok());
}

#[test]
fn validation_reports_the_width_before_the_dpi() {
    let error = Profile::from_json(&profile_json(300, 0, "escpos")).unwrap_err();
    assert_eq!(error.path(), Some("media.width_dots"));
}

#[test]
fn validation_messages_name_the_value() {
    let width = Profile::from_json(&profile_json(203, 0, "escpos")).unwrap_err();
    assert_eq!(
        width.to_string(),
        "media.width_dots: a printable width of 0 dots cannot hold text"
    );
    let dpi = Profile::from_json(&profile_json(300, 576, "escpos")).unwrap_err();
    assert_eq!(
        dpi.to_string(),
        "media.dpi: the dpi must fit the one-byte motion-unit command"
    );
    let star = Profile::from_json(&profile_json(180, 576, "starprnt")).unwrap_err();
    assert_eq!(star.to_string(), "media.dpi: StarPRNT prints at 203 dpi");
}

#[test]
fn generic_width_zero_reports_the_width_path() {
    let error = profile::generic(0, Protocol::EscPos).unwrap_err();
    assert_eq!(
        error.to_string(),
        "media.width_dots: a printable width of 0 dots cannot hold text"
    );
}

#[test]
fn the_native_line_advance_follows_the_protocol() {
    for profile in profile::builtin().expect("bundled data parses") {
        match profile.protocol {
            Protocol::EscPos => assert_eq!(
                u32::from(profile.native_line_advance()),
                (u32::from(profile.dpi()) + 3) / 6,
                "{}",
                profile.id
            ),
            Protocol::StarPrnt => assert_eq!(profile.native_line_advance(), 32, "{}", profile.id),
            _ => unreachable!("the builtin profiles use a known protocol"),
        }
    }
    let generic = profile::generic(576, Protocol::StarPrnt).expect("profile builds");
    assert_eq!(generic.native_line_advance(), 32);
}
