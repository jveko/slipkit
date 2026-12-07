//! Barcode symbol geometry and the Code 128 code-set plan.
#![cfg(feature = "builtin-profiles")]
use slipkit_core::barcode::{Code128Set, barcode_width, code128_set};
use slipkit_core::model::BarcodeKind;
use slipkit_core::profile::{Profile, by_id};

fn epson() -> Profile {
    by_id("TM-T20III").unwrap()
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
