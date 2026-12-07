//! Barcode symbol geometry and the Code 128 code-set plan.
//!
//! Code 39 and ITF print a narrow element of the module width and a wide
//! element that depends on the printer. [`wide_element`] gives the wide
//! element in dots:
//!
//! | Profile | Module 2 | Module 3 | Module 4 | Module 5 | Module 6 |
//! | --- | --- | --- | --- | --- | --- |
//! | StarPRNT | 6 | 9 | 12 | none | none |
//! | ESC/POS from Star at 203 dpi | 5 | 9 | 11 | 14 | 18 |
//! | other ESC/POS | 5 | 8 | 10 | 13 | 16 |
//!
//! A profile without a resolution counts as 203 dpi.

use crate::Profile;
use crate::model::BarcodeKind;
use crate::profile::Protocol;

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

/// Returns the printed wide element of `module`, in dots.
///
/// The table follows the protocol and the printer:
///
/// | Module | StarPRNT | Star ESC/POS at 203 dpi | other ESC/POS |
/// | --- | --- | --- | --- |
/// | 2 | 6 | 5 | 5 |
/// | 3 | 9 | 9 | 8 |
/// | 4 | 12 | 11 | 10 |
/// | 5 | none | 14 | 13 |
/// | 6 | none | 18 | 16 |
///
/// StarPRNT accepts modules 2 to 4 and ESC/POS accepts 2 to 6. A profile
/// without a resolution counts as 203 dpi. Returns `None` when the protocol or
/// profile has no such module.
///
/// # Examples
///
/// ```
/// use slipkit_core::barcode::wide_element;
/// use slipkit_core::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
///
/// let epson = Profile {
///     id: String::from("example"),
///     name: String::from("Example"),
///     vendor: String::from("Example"),
///     notes: String::new(),
///     aliases: Vec::new(),
///     protocol: Protocol::EscPos,
///     media: Media {
///         kind: MediaKind::Roll,
///         dpi: Some(203),
///         width_mm: None,
///         width_dots: Some(576),
///     },
///     fonts: Vec::new(),
///     code_pages: Vec::new(),
///     caps: Capabilities::default(),
/// };
/// assert_eq!(wide_element(3, &epson), Some(8));
/// assert_eq!(wide_element(1, &epson), None);
/// ```
pub fn wide_element(module: u8, profile: &Profile) -> Option<u8> {
    let index = usize::from(module.checked_sub(2)?);
    let table: &[u8] = match (profile.protocol, profile.vendor.as_str(), profile.dpi()) {
        (Protocol::StarPrnt, _, _) => &[6, 9, 12],
        (Protocol::EscPos, "Star Micronics", 203) => &[5, 9, 11, 14, 18],
        (Protocol::EscPos, _, _) => &[5, 8, 10, 13, 16],
    };
    table.get(index).copied()
}

/// The symbol width in dots at `module`.
///
/// Code 39 and ITF use the wide element of [`wide_element`]. A module without
/// one gives 0. The width is defined for modules 2 to 6 on ESC/POS and 2 to 4
/// on StarPRNT; callers reject a module outside those ranges before drawing.
/// The result saturates at [`u16::MAX`].
pub fn barcode_width(kind: BarcodeKind, data: &str, module: u8, profile: &Profile) -> u16 {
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
            let Some(wide) = wide_element(module, profile) else {
                return 0;
            };
            let w = u32::from(wide);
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
