//! Text encoding for the single-byte code pages receipt printers use.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use yore::code_pages as cp;

use crate::profile::{Profile, Protocol};

/// Code page assumed for slot 0 of an ESC/POS profile that does not name it.
const DEFAULT_PAGE: &str = "CP437";

/// Looks up a code page table by the name escpos-printer-db uses.
fn table(name: &str) -> Option<&'static dyn yore::CodePage> {
    Some(match name {
        "CP437" => &cp::CP437,
        "CP737" => &cp::CP737,
        "CP850" => &cp::CP850,
        "CP852" => &cp::CP852,
        "CP855" => &cp::CP855,
        "CP857" => &cp::CP857,
        "CP860" => &cp::CP860,
        "CP861" => &cp::CP861,
        "CP862" => &cp::CP862,
        "CP863" => &cp::CP863,
        "CP864" => &cp::CP864,
        "CP865" => &cp::CP865,
        "CP866" => &cp::CP866,
        "CP869" => &cp::CP869,
        "CP874" => &cp::CP874,
        "CP1250" => &cp::CP1250,
        "CP1251" => &cp::CP1251,
        "CP1252" => &cp::CP1252,
        "CP1253" => &cp::CP1253,
        "CP1254" => &cp::CP1254,
        "CP1255" => &cp::CP1255,
        "CP1256" => &cp::CP1256,
        "CP1257" => &cp::CP1257,
        "CP1258" => &cp::CP1258,
        _ => return None,
    })
}

/// Name of the code page in a printer slot.
///
/// Slot 0 falls back to CP437 only for ESC/POS profiles: it is that protocol's
/// power-on page. A StarPRNT profile must name slot 0, because its Normal page
/// need not use CP437.
fn slot_name(profile: &Profile, slot: u8) -> Option<&str> {
    profile
        .code_pages
        .iter()
        .find(|page| page.slot == slot)
        .map(|page| page.name.as_str())
        .or_else(|| (slot == 0 && profile.protocol == Protocol::EscPos).then_some(DEFAULT_PAGE))
}

fn slot_table(profile: &Profile, slot: u8) -> Option<&'static dyn yore::CodePage> {
    slot_name(profile, slot).and_then(table)
}

/// Tells whether `character` is a one-cell space that may print as a space.
///
/// These spaces carry layout meaning a code page need not store: they do not
/// break a line, yet they occupy one cell. The set holds U+00A0, U+1680,
/// U+2000 to U+200A, U+202F and U+205F.
fn is_substitutable_space(character: char) -> bool {
    matches!(character, '\u{A0}' | '\u{1680}' | '\u{202F}' | '\u{205F}')
        || ('\u{2000}'..='\u{200A}').contains(&character)
}

/// Tells whether `table` has no byte for `character`.
fn lacks_byte(table: &dyn yore::CodePage, character: char) -> bool {
    let mut buffer = [0; 4];
    table.encode(character.encode_utf8(&mut buffer)).is_err()
}

/// Maps every substitutable space the table lacks to U+0020.
///
/// Borrows the text when the table covers each space it holds.
fn substitute_missing_spaces<'t>(table: &dyn yore::CodePage, text: &'t str) -> Cow<'t, str> {
    let substitutes =
        |character: char| is_substitutable_space(character) && lacks_byte(table, character);
    if !text.chars().any(substitutes) {
        return Cow::Borrowed(text);
    }
    Cow::Owned(
        text.chars()
            .map(|character| {
                if substitutes(character) {
                    ' '
                } else {
                    character
                }
            })
            .collect(),
    )
}

/// Encodes `text` for the code page in `slot`.
///
/// Returns `None` when the slot is unknown or any character has no printable
/// byte in that page. Characters that map to control bytes (below 0x20 or
/// 0x7F) are rejected too: in a command stream they would be read as commands.
/// A page is usable only when its bytes decode back to the same text, so a
/// page with a many-to-one mapping never prints a different character.
///
/// A one-cell space the page lacks prints as U+0020. A page that has a byte
/// for the space keeps it.
pub(crate) fn encode(profile: &Profile, slot: u8, text: &str) -> Option<Vec<u8>> {
    let table = slot_table(profile, slot)?;
    let text = substitute_missing_spaces(table, text);
    let bytes = table.encode(&text).ok()?;
    if bytes.iter().any(|&byte| byte < 0x20 || byte == 0x7F) {
        return None;
    }
    if decode(profile, slot, &bytes) != text.as_ref() {
        return None;
    }
    Some(bytes.into_owned())
}

/// Decodes printable bytes received in `slot`. Unknown slots decode as CP437.
/// Bytes without a mapping become U+FFFD.
pub(crate) fn decode(profile: &Profile, slot: u8, bytes: &[u8]) -> String {
    let table = slot_table(profile, slot).unwrap_or(&cp::CP437);
    match table.decode_lossy(bytes) {
        Cow::Borrowed(text) => String::from(text),
        Cow::Owned(text) => text,
    }
}

/// Chooses the first code page that encodes every text in `texts`.
///
/// Slot 0 comes first, with the ESC/POS power-on CP437 fallback when an ESC/POS
/// profile omits it. The profile's other slots follow in order, deduplicated. A
/// candidate qualifies when its slot maps to a table and every text encodes to
/// printable bytes that decode back to the same text.
pub(crate) fn choose(profile: &Profile, texts: &[&str]) -> Option<u8> {
    let mut candidates = Vec::new();
    candidates.push(0);
    for page in &profile.code_pages {
        if !candidates.contains(&page.slot) {
            candidates.push(page.slot);
        }
    }
    candidates.into_iter().find(|&slot| {
        slot_table(profile, slot).is_some()
            && texts
                .iter()
                .all(|text| encode(profile, slot, text).is_some())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{Capabilities, CodePageSlot, Media, MediaKind, Protocol};
    use alloc::string::String;

    fn profile(pages: &[(u8, &str)]) -> Profile {
        Profile {
            id: "test".into(),
            name: "test".into(),
            vendor: "test".into(),
            notes: String::new(),
            aliases: Vec::new(),
            protocol: Protocol::EscPos,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: None,
                width_dots: Some(576),
            },
            fonts: Vec::new(),
            code_pages: pages
                .iter()
                .map(|&(slot, name)| CodePageSlot {
                    slot,
                    name: name.into(),
                })
                .collect(),
            caps: Capabilities::default(),
        }
    }

    fn star_profile(pages: &[(u8, &str)]) -> Profile {
        Profile {
            protocol: Protocol::StarPrnt,
            ..profile(pages)
        }
    }

    #[test]
    fn slot_zero_fallback_is_escpos_only() {
        let escpos = profile(&[(1, "CP437")]);
        assert_eq!(slot_name(&escpos, 0), Some("CP437"));
        assert!(encode(&escpos, 0, "Hi").is_some());

        let star = star_profile(&[(1, "CP437")]);
        assert_eq!(slot_name(&star, 0), None);
        assert_eq!(encode(&star, 0, "Hi"), None);
        assert_eq!(choose(&star, &["Hi"]), Some(1));
    }

    #[test]
    fn choose_uses_slot_zero_then_profile_order() {
        let printer = profile(&[(0, "CP437"), (16, "CP1252")]);
        assert_eq!(choose(&printer, &["plain"]), Some(0));
        assert_eq!(choose(&printer, &["€"]), Some(16));
    }

    #[test]
    fn choose_returns_none_when_no_page_fits() {
        let printer = profile(&[(0, "CP437")]);
        assert_eq!(choose(&printer, &["漢"]), None);
    }

    #[test]
    fn choose_skips_slots_without_a_yore_table() {
        let printer = profile(&[(0, "CP437"), (5, "CP858"), (16, "CP1252")]);
        assert_eq!(choose(&printer, &["€"]), Some(16));
        let only_unknown = profile(&[(0, "CP437"), (5, "CP858")]);
        assert_eq!(choose(&only_unknown, &["€"]), None);
    }

    #[test]
    fn ascii_encodes_in_cp437() {
        let printer = profile(&[(0, "CP437")]);
        assert_eq!(encode(&printer, 0, "Kopi 25.000").unwrap(), b"Kopi 25.000");
    }

    #[test]
    fn accented_text_uses_the_code_page() {
        let printer = profile(&[(0, "CP437"), (16, "CP1252")]);
        assert_eq!(encode(&printer, 0, "café").unwrap(), b"caf\x82");
        assert_eq!(encode(&printer, 16, "café").unwrap(), b"caf\xE9");
        assert_eq!(encode(&printer, 0, "€"), None, "CP437 has no euro sign");
        assert_eq!(encode(&printer, 16, "€").unwrap(), b"\x80");
    }

    #[test]
    fn characters_mapping_to_control_bytes_are_rejected() {
        let printer = profile(&[(0, "CP437")]);
        assert_eq!(encode(&printer, 0, "☺"), None, "CP437 puts ☺ at 0x01");
        assert_eq!(encode(&printer, 0, "a\nb"), None);
    }

    #[test]
    fn a_page_that_decodes_differently_is_rejected() {
        assert_eq!(encode(&profile(&[(0, "CP864")]), 0, "%"), None);
        assert!(encode(&profile(&[(0, "CP437")]), 0, "abc").is_some());
    }

    #[test]
    fn choose_falls_through_a_page_that_does_not_round_trip() {
        let printer = profile(&[(0, "CP864"), (16, "CP1252")]);
        assert_eq!(choose(&printer, &["%"]), Some(16));
    }

    #[test]
    fn unknown_slots_and_pages_do_not_encode() {
        let printer = profile(&[(0, "CP437"), (19, "CP858")]);
        assert_eq!(encode(&printer, 19, "a"), None, "yore has no CP858");
        assert_eq!(encode(&printer, 42, "a"), None);
    }

    #[test]
    fn decode_reverses_encode() {
        let printer = profile(&[(0, "CP437"), (17, "CP866")]);
        let bytes = encode(&printer, 17, "Привет").unwrap();
        assert_eq!(decode(&printer, 17, &bytes), "Привет");
    }

    #[test]
    fn every_table_encodes_a_space() {
        for name in [
            "CP437", "CP737", "CP850", "CP852", "CP855", "CP857", "CP860", "CP861", "CP862",
            "CP863", "CP864", "CP865", "CP866", "CP869", "CP874", "CP1250", "CP1251", "CP1252",
            "CP1253", "CP1254", "CP1255", "CP1256", "CP1257", "CP1258",
        ] {
            let table = table(name).expect("the table exists");
            assert_eq!(
                table.encode(" ").expect("a space encodes").as_ref(),
                b" ",
                "{name}"
            );
        }
    }

    #[cfg(feature = "builtin-profiles")]
    #[test]
    fn every_selectable_page_encodes_a_space() {
        // `choose` can only pick a slot whose name maps to a table, so pages
        // without a table (OXHOO-EUROPEAN, CP932, CP858, TCVN-3-*) are skipped.
        let mut checked = 0_usize;
        for profile in crate::profile::builtin().expect("bundled profiles parse") {
            for page in &profile.code_pages {
                if slot_table(&profile, page.slot).is_none() {
                    continue;
                }
                assert!(
                    encode(&profile, page.slot, " ").is_some(),
                    "{} slot {}",
                    profile.id,
                    page.slot
                );
                checked += 1;
            }
            if profile.protocol == Protocol::EscPos
                && profile.code_pages.iter().all(|page| page.slot != 0)
                && slot_table(&profile, 0).is_some()
            {
                assert!(
                    encode(&profile, 0, " ").is_some(),
                    "{} implied slot 0",
                    profile.id
                );
                checked += 1;
            }
        }
        assert!(checked > 0, "no selectable page was checked");
    }

    #[test]
    fn the_substitutable_space_set_is_exactly_the_one_cell_spaces() {
        for member in [
            '\u{A0}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}',
            '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{202F}',
            '\u{205F}',
        ] {
            assert!(is_substitutable_space(member), "{member:?}");
        }
        for other in ['\u{1FFF}', '\u{200B}', ' ', '\u{3000}'] {
            assert!(!is_substitutable_space(other), "{other:?}");
        }
    }
}
