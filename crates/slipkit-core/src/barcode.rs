//! Barcode symbol geometry and the Code 128 code-set plan.

use crate::Profile;
use crate::model::BarcodeKind;

/// The Code 128 code set used for a payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code128Set {
    /// Alphanumeric set B.
    B,
    /// Double-density numeric set C.
    C,
}

/// Returns set C for a non-empty, even, all-ASCII-digit payload; set B
/// otherwise.
pub fn code128_set(data: &str) -> Code128Set {
    if !data.is_empty() && data.len().is_multiple_of(2) && data.bytes().all(|b| b.is_ascii_digit())
    {
        Code128Set::C
    } else {
        Code128Set::B
    }
}

/// The symbol width in dots at `module`.
///
/// The Code 39/ITF wide element is 3:1. The width is defined for modules 2..=6
/// on ESC/POS and 2..=4 on StarPRNT; callers reject a module outside those
/// ranges before drawing. The result saturates at [`u16::MAX`].
pub fn barcode_width(kind: BarcodeKind, data: &str, module: u8, _profile: &Profile) -> u16 {
    let m = u32::from(module);
    let modules: u32 = match kind {
        BarcodeKind::Ean13 | BarcodeKind::Upca => 95,
        BarcodeKind::Ean8 => 67,
        BarcodeKind::Code128 => match code128_set(data) {
            Code128Set::B => {
                let chars = data.chars().fold(0u32, |acc, c| {
                    acc.saturating_add(if c == '{' { 2 } else { 1 })
                });
                chars
                    .saturating_add(2)
                    .saturating_mul(11)
                    .saturating_add(13)
            }
            Code128Set::C => (data.len() as u32 / 2)
                .saturating_add(2)
                .saturating_mul(11)
                .saturating_add(13),
        },
        BarcodeKind::Code39 | BarcodeKind::Itf => {
            let w = m * 3;
            let total = if kind == BarcodeKind::Code39 {
                let chars = (data.chars().count() as u32).saturating_add(2);
                chars
                    .saturating_mul(m.saturating_mul(6).saturating_add(w.saturating_mul(3)))
                    .saturating_add(chars.saturating_sub(1).saturating_mul(m))
            } else {
                let pairs = data.len() as u32 / 2;
                pairs
                    .saturating_mul(m.saturating_mul(6).saturating_add(w.saturating_mul(4)))
                    .saturating_add(m.saturating_mul(6).saturating_add(w))
            };
            return total.min(u32::from(u16::MAX)) as u16;
        }
    };
    modules.saturating_mul(m).min(u32::from(u16::MAX)) as u16
}
