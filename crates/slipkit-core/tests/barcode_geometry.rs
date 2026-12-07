//! Barcode symbol geometry and the Code 128 code-set plan.
#![cfg(feature = "builtin-profiles")]
use slipkit_core::barcode::{Code128Set, barcode_width, code128_set, wide_element};
use slipkit_core::model::BarcodeKind;
use slipkit_core::profile::{Profile, by_id};

fn epson() -> Profile {
    by_id("TM-T20III").unwrap()
}

fn star() -> Profile {
    by_id("TSP600").unwrap()
}

#[test]
fn code128_set_is_c_for_even_all_digits() {
    for data in ["00", "1234", "1234567890123456"] {
        assert_eq!(code128_set(data), Code128Set::C, "{data}");
    }
    for data in ["123", "A1", "ORD000123", "", "{B"] {
        assert_eq!(code128_set(data), Code128Set::B, "{data}");
    }
}

#[test]
fn code128_widths_match_the_symbol() {
    // B: 11*(chars+2)+13; C: 11*(pairs+2)+13; times the module.
    assert_eq!(
        barcode_width(BarcodeKind::Code128, "ABC-123", 3, &epson()),
        336
    );
    assert_eq!(
        barcode_width(BarcodeKind::Code128, "12345678", 3, &epson()),
        237
    );
    assert_eq!(
        barcode_width(BarcodeKind::Code128, "12345678", 2, &epson()),
        158
    );
    assert_eq!(
        barcode_width(BarcodeKind::Code128, "123456", 3, &epson()),
        204
    );
    assert_eq!(
        barcode_width(BarcodeKind::Code128, "1234567", 3, &epson()),
        336
    );
    // A literal `{` reaches the printer doubled, so it counts as two.
    assert_eq!(barcode_width(BarcodeKind::Code128, "A{1", 3, &epson()), 237);
}

#[test]
fn width_saturates_at_the_u16_limit() {
    let data = "A".repeat(2000);
    assert_eq!(
        barcode_width(BarcodeKind::Code39, &data, 6, &epson()),
        u16::MAX
    );
    assert_eq!(
        barcode_width(BarcodeKind::Code128, &data, 6, &epson()),
        u16::MAX
    );
}

#[test]
fn width_saturates_a_huge_payload_at_a_high_module() {
    // A 2,000,000-character set B payload at module 255 overflows u32 without
    // saturating multiplication; the result is the u16 limit.
    let letters = "A".repeat(2_000_000);
    assert_eq!(
        barcode_width(BarcodeKind::Code128, &letters, 255, &epson()),
        u16::MAX
    );
    let digits = "1".repeat(2_000_000);
    assert_eq!(
        barcode_width(BarcodeKind::Code128, &digits, 255, &epson()),
        u16::MAX
    );
}

#[test]
fn code128_boundaries_on_58_mm() {
    for (data, module, width) in [
        ("ABCDEFGH", 3, 369),
        ("ABCDEFGHI", 2, 268),
        ("ABCDEFGHIJKLMN", 2, 378),
        ("ABCDEFGHIJKLMNO", 2, 400),
        ("1234567890123456", 3, 369),
        ("123456789012345678", 2, 268),
        ("1234567890123456789012345678", 2, 378),
        ("123456789012345678901234567890", 2, 400),
    ] {
        assert_eq!(
            barcode_width(BarcodeKind::Code128, data, module, &epson()),
            width,
            "{data}"
        );
    }
}

#[test]
fn code128_boundaries_on_80_mm() {
    for (data, module, width) in [
        ("ABCDEFGHIJKLMN", 3, 567),
        ("ABCDEFGHIJKLMNO", 2, 400),
        ("ABCDEFGHIJKLMNOPQRSTUVW", 2, 576),
        ("ABCDEFGHIJKLMNOPQRSTUVWX", 2, 598),
        ("1234567890123456789012345678", 3, 567),
        ("123456789012345678901234567890", 2, 400),
        ("1234567890123456789012345678901234567890123456", 2, 576),
        ("123456789012345678901234567890123456789012345678", 2, 598),
    ] {
        assert_eq!(
            barcode_width(BarcodeKind::Code128, data, module, &epson()),
            width,
            "{data}"
        );
    }
}

#[test]
fn wide_element_matches_the_printed_wide_bar() {
    let e = epson();
    let s = star();
    let spr = by_id("TSP100IV").unwrap();
    for (module, e_w, s_w, spr_w) in [
        (2u8, Some(5u8), Some(5u8), Some(6u8)),
        (3, Some(8), Some(9), Some(9)),
        (4, Some(10), Some(11), Some(12)),
        (5, Some(13), Some(14), None),
        (6, Some(16), Some(18), None),
    ] {
        assert_eq!(wide_element(module, &e), e_w, "epson {module}");
        assert_eq!(wide_element(module, &s), s_w, "star {module}");
        assert_eq!(wide_element(module, &spr), spr_w, "starprnt {module}");
    }
    assert_eq!(wide_element(1, &e), None);
    assert_eq!(wide_element(7, &e), None);
    assert_eq!(wide_element(3, &by_id("SP2000").unwrap()), Some(8));
    let mut missing = by_id("TUP500").unwrap();
    missing.media.dpi = None;
    assert_eq!(wide_element(3, &missing), Some(9));
}

#[test]
fn code39_and_itf_use_the_vendor_wide_element() {
    let e = epson();
    let s = star();
    let spr = by_id("TSP100IV").unwrap();
    assert_eq!(barcode_width(BarcodeKind::Code39, "AB", 3, &e), 177);
    assert_eq!(barcode_width(BarcodeKind::Code39, "AB", 3, &s), 189);
    assert_eq!(barcode_width(BarcodeKind::Code39, "AB", 3, &spr), 189);
    assert_eq!(barcode_width(BarcodeKind::Code39, "AB", 2, &e), 114);
    assert_eq!(barcode_width(BarcodeKind::Code39, "AB", 2, &s), 114);
    assert_eq!(barcode_width(BarcodeKind::Code39, "AB", 2, &spr), 126);
    assert_eq!(barcode_width(BarcodeKind::Itf, "1234", 3, &e), 126);
    assert_eq!(barcode_width(BarcodeKind::Itf, "1234", 3, &s), 135);
    assert_eq!(barcode_width(BarcodeKind::Itf, "1234", 3, &spr), 135);
    assert_eq!(barcode_width(BarcodeKind::Itf, "1234", 2, &e), 81);
    assert_eq!(barcode_width(BarcodeKind::Itf, "1234", 2, &s), 81);
    assert_eq!(barcode_width(BarcodeKind::Itf, "1234", 2, &spr), 90);
    assert_eq!(barcode_width(BarcodeKind::Code39, "AB", 1, &e), 0);
    assert_eq!(barcode_width(BarcodeKind::Itf, "1234", 7, &s), 0);
}

#[test]
fn ean_and_upc_widths() {
    assert_eq!(
        barcode_width(BarcodeKind::Ean13, "5901234123457", 3, &epson()),
        285
    );
    assert_eq!(
        barcode_width(BarcodeKind::Ean8, "96385074", 3, &epson()),
        201
    );
    assert_eq!(
        barcode_width(BarcodeKind::Upca, "123456789012", 3, &epson()),
        285
    );
    assert_eq!(
        barcode_width(BarcodeKind::Ean13, "5901234123457", 2, &epson()),
        190
    );
    assert_eq!(
        barcode_width(BarcodeKind::Ean8, "96385074", 2, &epson()),
        134
    );
    assert_eq!(
        barcode_width(BarcodeKind::Upca, "123456789012", 2, &epson()),
        190
    );
}
