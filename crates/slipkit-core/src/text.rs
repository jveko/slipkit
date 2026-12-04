//! The ranges of Unicode scripts that need shaped raster output.
//!
//! A character in one of these ranges is drawn by the shaped text path rather
//! than by a printer code page, because shaping joins, reorders or mirrors the
//! letters. The list is frozen at Unicode 18.0.0 and follows Unicode blocks,
//! sometimes with a range ending just past a block or at an assigned code
//! point outside it. Common and unassigned code points inside a listed range
//! are shaped too. That costs a raster fallback and never prints a wrong
//! glyph.

/// Inclusive Unicode code point ranges that need shaping, sorted by start.
const RANGES: &[(u32, u32)] = &[
    (0x0590, 0x05FF),
    (0x0600, 0x06FF),
    (0x0700, 0x074F),
    (0x0750, 0x077F),
    (0x0780, 0x07BF),
    (0x07C0, 0x07FF),
    (0x0800, 0x083F),
    (0x0840, 0x085F),
    (0x0860, 0x086F),
    (0x0870, 0x089F),
    (0x08A0, 0x08FF),
    (0x0900, 0x097F),
    (0x0980, 0x09FF),
    (0x0A00, 0x0A7F),
    (0x0A80, 0x0AFF),
    (0x0B00, 0x0B7F),
    (0x0B80, 0x0BFF),
    (0x0C00, 0x0C7F),
    (0x0C80, 0x0CFF),
    (0x0D00, 0x0D7F),
    (0x0D80, 0x0DFF),
    (0x0E00, 0x0E7F),
    (0x0E80, 0x0EFF),
    (0x0F00, 0x0FFF),
    (0x1000, 0x109F),
    (0x1780, 0x17FF),
    (0x1800, 0x18AF),
    (0x1900, 0x194F),
    (0x19E0, 0x19FF),
    (0x1A00, 0x1A1F),
    (0x1A20, 0x1AAF),
    (0x1B00, 0x1B7F),
    (0x1B80, 0x1BBF),
    (0x1BC0, 0x1BFF),
    (0x1C00, 0x1C4F),
    (0x1CC0, 0x1CCF),
    (0xA800, 0xA82F),
    (0xA840, 0xA87F),
    (0xA880, 0xA8DF),
    (0xA8E0, 0xA8FF),
    (0xA900, 0xA92F),
    (0xA930, 0xA95F),
    (0xA980, 0xA9DF),
    (0xA9E0, 0xA9FF),
    (0xAA00, 0xAA5F),
    (0xAA60, 0xAA7F),
    (0xAA80, 0xAADF),
    (0xAAE0, 0xAAFF),
    (0xABC0, 0xABFF),
    (0xFB00, 0xFB4F),
    (0xFB50, 0xFDFF),
    (0xFE70, 0xFEFF),
    (0x10800, 0x1083F),
    (0x10840, 0x1085F),
    (0x10860, 0x1087F),
    (0x10880, 0x108AF),
    (0x108E0, 0x108FF),
    (0x10900, 0x1095F),
    (0x10980, 0x109FF),
    (0x10A00, 0x10A5F),
    (0x10A60, 0x10A7F),
    (0x10A80, 0x10A9F),
    (0x10AC0, 0x10AFF),
    (0x10B00, 0x10B3F),
    (0x10B40, 0x10B5F),
    (0x10B60, 0x10B7F),
    (0x10B80, 0x10BAF),
    (0x10C00, 0x10C4F),
    (0x10C80, 0x10CFF),
    (0x10D00, 0x10D8F),
    (0x10E60, 0x10E7F),
    (0x10E80, 0x10EBF),
    (0x10EC0, 0x10EFF),
    (0x10F00, 0x10FAF),
    (0x10FB0, 0x10FFF),
    (0x11000, 0x1107F),
    (0x11080, 0x110CF),
    (0x11100, 0x1114F),
    (0x11180, 0x111DF),
    (0x111E0, 0x111FF),
    (0x11200, 0x1124F),
    (0x112B0, 0x112FF),
    (0x11300, 0x1137F),
    (0x11380, 0x113FF),
    (0x11400, 0x1147F),
    (0x11480, 0x114DF),
    (0x11580, 0x115FF),
    (0x11600, 0x1165F),
    (0x11660, 0x1167F),
    (0x11680, 0x116CF),
    (0x116D0, 0x116FF),
    (0x11700, 0x1174F),
    (0x11800, 0x1184F),
    (0x119A0, 0x119FF),
    (0x11A00, 0x11A4F),
    (0x11A50, 0x11AAF),
    (0x11B00, 0x11B0A),
    (0x11B60, 0x11B7F),
    (0x11BC0, 0x11BFF),
    (0x11C00, 0x11C6F),
    (0x11C70, 0x11CBF),
    (0x11D00, 0x11D5F),
    (0x11D60, 0x11DAF),
    (0x11DB0, 0x11DEF),
    (0x11DF0, 0x11DFF),
    (0x11EE0, 0x11EFF),
    (0x11F00, 0x11F5F),
    (0x11FC0, 0x11FFF),
    (0x16100, 0x1613F),
    (0x16D40, 0x16D7F),
    (0x16EA0, 0x16EDF),
    (0x1E5D0, 0x1E5FF),
    (0x1E800, 0x1E8DF),
    (0x1E900, 0x1E95F),
    (0x1EE00, 0x1EEFF),
];

/// Returns whether `text` contains a character that needs shaping.
pub(crate) fn needs_shaping(text: &str) -> bool {
    text.chars().any(needs_shaping_char)
}

/// Returns whether `character` belongs to a block that needs shaping.
pub(crate) fn needs_shaping_char(character: char) -> bool {
    let code_point = u32::from(character);
    let index = RANGES.partition_point(|&(start, _)| start <= code_point);
    match index.checked_sub(1) {
        Some(index) => code_point <= RANGES[index].1,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeSet;

    use super::{RANGES, needs_shaping, needs_shaping_char};

    /// The official Unicode 18.0.0 `Scripts.txt` data, used as a test fixture.
    const FIXTURE: &str = include_str!("../tests/data/Scripts-18.0.0.txt");

    /// Scripts whose code points the table covers completely.
    const SHAPING_SCRIPTS: &[&str] = &[
        "Adlam",
        "Ahom",
        "Arabic",
        "Avestan",
        "Balinese",
        "Batak",
        "Bengali",
        "Beria_Erfe",
        "Bhaiksuki",
        "Brahmi",
        "Buginese",
        "Chakma",
        "Cham",
        "Chorasmian",
        "Cypriot",
        "Devanagari",
        "Dogra",
        "Elymaic",
        "Garay",
        "Grantha",
        "Gujarati",
        "Gunjala_Gondi",
        "Gurmukhi",
        "Gurung_Khema",
        "Hanifi_Rohingya",
        "Hatran",
        "Hebrew",
        "Imperial_Aramaic",
        "Inscriptional_Pahlavi",
        "Inscriptional_Parthian",
        "Javanese",
        "Kaithi",
        "Kannada",
        "Kawi",
        "Kayah_Li",
        "Kharoshthi",
        "Khmer",
        "Khojki",
        "Khudawadi",
        "Kirat_Rai",
        "Lao",
        "Lepcha",
        "Limbu",
        "Lydian",
        "Makasar",
        "Malayalam",
        "Mandaic",
        "Manichaean",
        "Marchen",
        "Masaram_Gondi",
        "Meetei_Mayek",
        "Mende_Kikakui",
        "Meroitic_Cursive",
        "Meroitic_Hieroglyphs",
        "Modi",
        "Mongolian",
        "Myanmar",
        "Nabataean",
        "Nandinagari",
        "Newa",
        "Nko",
        "Ol_Onal",
        "Old_Hungarian",
        "Old_North_Arabian",
        "Old_Sogdian",
        "Old_South_Arabian",
        "Old_Turkic",
        "Old_Uyghur",
        "Oriya",
        "Palmyrene",
        "Phags_Pa",
        "Phoenician",
        "Psalter_Pahlavi",
        "Rejang",
        "Samaritan",
        "Saurashtra",
        "Sharada",
        "Siddham",
        "Sidetic",
        "Sinhala",
        "Sogdian",
        "Soyombo",
        "Sundanese",
        "Sunuwar",
        "Syloti_Nagri",
        "Syriac",
        "Tai_Tham",
        "Tai_Viet",
        "Takri",
        "Tamil",
        "Telugu",
        "Thaana",
        "Thai",
        "Tibetan",
        "Tirhuta",
        "Tolong_Siki",
        "Tulu_Tigalari",
        "Yezidi",
        "Zanabazar_Square",
    ];

    /// One code point per listed script.
    const SAMPLE_CODE_POINTS: &[(char, &str)] = &[
        ('\u{1E900}', "Adlam"),
        ('\u{11700}', "Ahom"),
        ('\u{0600}', "Arabic"),
        ('\u{10B00}', "Avestan"),
        ('\u{1B00}', "Balinese"),
        ('\u{1BC0}', "Batak"),
        ('\u{11DF0}', "Bengali"),
        ('\u{16EA0}', "Beria_Erfe"),
        ('\u{11C00}', "Bhaiksuki"),
        ('\u{11000}', "Brahmi"),
        ('\u{1A00}', "Buginese"),
        ('\u{11100}', "Chakma"),
        ('\u{AA00}', "Cham"),
        ('\u{10FB0}', "Chorasmian"),
        ('\u{10800}', "Cypriot"),
        ('\u{0900}', "Devanagari"),
        ('\u{11800}', "Dogra"),
        ('\u{10FE0}', "Elymaic"),
        ('\u{10D40}', "Garay"),
        ('\u{11300}', "Grantha"),
        ('\u{0A81}', "Gujarati"),
        ('\u{11D60}', "Gunjala_Gondi"),
        ('\u{0A01}', "Gurmukhi"),
        ('\u{16100}', "Gurung_Khema"),
        ('\u{10D00}', "Hanifi_Rohingya"),
        ('\u{108E0}', "Hatran"),
        ('\u{0591}', "Hebrew"),
        ('\u{10840}', "Imperial_Aramaic"),
        ('\u{10B60}', "Inscriptional_Pahlavi"),
        ('\u{10B40}', "Inscriptional_Parthian"),
        ('\u{A980}', "Javanese"),
        ('\u{11080}', "Kaithi"),
        ('\u{0C80}', "Kannada"),
        ('\u{11F00}', "Kawi"),
        ('\u{A900}', "Kayah_Li"),
        ('\u{10A00}', "Kharoshthi"),
        ('\u{19E0}', "Khmer"),
        ('\u{11200}', "Khojki"),
        ('\u{112B0}', "Khudawadi"),
        ('\u{16D40}', "Kirat_Rai"),
        ('\u{0E81}', "Lao"),
        ('\u{1C00}', "Lepcha"),
        ('\u{1900}', "Limbu"),
        ('\u{10920}', "Lydian"),
        ('\u{11EE0}', "Makasar"),
        ('\u{0D00}', "Malayalam"),
        ('\u{0840}', "Mandaic"),
        ('\u{10AC0}', "Manichaean"),
        ('\u{11C70}', "Marchen"),
        ('\u{11D00}', "Masaram_Gondi"),
        ('\u{AAE0}', "Meetei_Mayek"),
        ('\u{1E800}', "Mende_Kikakui"),
        ('\u{109A0}', "Meroitic_Cursive"),
        ('\u{10980}', "Meroitic_Hieroglyphs"),
        ('\u{11600}', "Modi"),
        ('\u{1800}', "Mongolian"),
        ('\u{116D0}', "Myanmar"),
        ('\u{10880}', "Nabataean"),
        ('\u{119A0}', "Nandinagari"),
        ('\u{11400}', "Newa"),
        ('\u{07C0}', "Nko"),
        ('\u{1E5D0}', "Ol_Onal"),
        ('\u{10C80}', "Old_Hungarian"),
        ('\u{10A80}', "Old_North_Arabian"),
        ('\u{10F00}', "Old_Sogdian"),
        ('\u{10A60}', "Old_South_Arabian"),
        ('\u{10C00}', "Old_Turkic"),
        ('\u{10F70}', "Old_Uyghur"),
        ('\u{0B01}', "Oriya"),
        ('\u{10860}', "Palmyrene"),
        ('\u{A840}', "Phags_Pa"),
        ('\u{10900}', "Phoenician"),
        ('\u{10B80}', "Psalter_Pahlavi"),
        ('\u{A930}', "Rejang"),
        ('\u{0800}', "Samaritan"),
        ('\u{A880}', "Saurashtra"),
        ('\u{11180}', "Sharada"),
        ('\u{11580}', "Siddham"),
        ('\u{10940}', "Sidetic"),
        ('\u{111E1}', "Sinhala"),
        ('\u{10F30}', "Sogdian"),
        ('\u{11A50}', "Soyombo"),
        ('\u{1B80}', "Sundanese"),
        ('\u{11BC0}', "Sunuwar"),
        ('\u{A800}', "Syloti_Nagri"),
        ('\u{0700}', "Syriac"),
        ('\u{1A20}', "Tai_Tham"),
        ('\u{AA80}', "Tai_Viet"),
        ('\u{11680}', "Takri"),
        ('\u{11FC0}', "Tamil"),
        ('\u{0C00}', "Telugu"),
        ('\u{0780}', "Thaana"),
        ('\u{0E01}', "Thai"),
        ('\u{0F00}', "Tibetan"),
        ('\u{11480}', "Tirhuta"),
        ('\u{11DB0}', "Tolong_Siki"),
        ('\u{11380}', "Tulu_Tigalari"),
        ('\u{10E80}', "Yezidi"),
        ('\u{11A00}', "Zanabazar_Square"),
    ];

    fn parse_range(range: &str) -> (u32, u32) {
        match range.split_once("..") {
            Some((start, end)) => (
                u32::from_str_radix(start.trim(), 16).expect("range start"),
                u32::from_str_radix(end.trim(), 16).expect("range end"),
            ),
            None => {
                let code_point = u32::from_str_radix(range.trim(), 16).expect("code point");
                (code_point, code_point)
            }
        }
    }

    fn inside_a_range(code_point: u32) -> bool {
        RANGES
            .iter()
            .any(|&(start, end)| start <= code_point && code_point <= end)
    }

    #[test]
    fn one_known_code_point_per_listed_script_is_shaped() {
        for &(character, script) in SAMPLE_CODE_POINTS {
            assert!(SHAPING_SCRIPTS.contains(&script), "{script} has no entry");
            assert!(
                needs_shaping_char(character),
                "{script} U+{:04X} is not shaped",
                u32::from(character)
            );
        }
    }

    #[test]
    fn the_table_is_sorted_and_disjoint() {
        for pair in RANGES.windows(2) {
            assert!(
                pair[0].1 < pair[1].0,
                "ranges {:?} and {:?} overlap or are out of order",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn every_range_boundary_has_the_expected_result() {
        for &(start, end) in RANGES {
            for (code_point, expected) in [(start, true), (end, true)] {
                assert_eq!(
                    needs_shaping_char(char::from_u32(code_point).expect("boundary character")),
                    expected,
                    "U+{code_point:04X} inside {start:04X}..={end:04X}"
                );
            }
            for code_point in [start - 1, end + 1] {
                assert_eq!(
                    needs_shaping_char(char::from_u32(code_point).expect("boundary character")),
                    inside_a_range(code_point),
                    "U+{code_point:04X} next to {start:04X}..={end:04X}"
                );
            }
        }
    }

    #[test]
    fn cell_scripts_do_not_need_shaping() {
        for character in ['A', 'é', 'Ω', 'Я', '一', '가', '©', '1', ' '] {
            assert!(
                !needs_shaping_char(character),
                "U+{:04X} is shaped",
                u32::from(character)
            );
        }
        assert!(!needs_shaping(""));
        assert!(!needs_shaping("Herzlich willkommen in 漢字"));
    }

    #[test]
    fn any_shaped_character_marks_the_text() {
        assert!(needs_shaping("Total 12.500 مرحبا"));
        assert!(needs_shaping("abc\u{05D0}"));
    }

    #[test]
    fn the_fixture_has_no_false_negatives_for_listed_scripts() {
        let mut seen = BTreeSet::new();
        for line in FIXTURE.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((range, script)) = line.split_once(';') else {
                continue;
            };
            let script = script.trim();
            if !SHAPING_SCRIPTS.contains(&script) {
                continue;
            }
            seen.insert(script);
            let (start, end) = parse_range(range);
            for code_point in start..=end {
                let character = char::from_u32(code_point).expect("fixture code point");
                assert!(
                    needs_shaping_char(character),
                    "{script} U+{code_point:04X} is not shaped"
                );
            }
        }
        assert_eq!(
            seen.len(),
            SHAPING_SCRIPTS.len(),
            "every listed script must appear in the fixture"
        );
    }
}
