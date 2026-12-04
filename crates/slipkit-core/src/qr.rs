//! Byte-mode capacities of QR symbols at each error correction level.
//!
//! Each table holds the capacity of versions 1 through 40 for one level
//! (ISO/IEC 18004).

use crate::model::Ecc;

const L: [u16; 40] = [
    17, 32, 53, 78, 106, 134, 154, 192, 230, 271, 321, 367, 425, 458, 520, 586, 644, 718, 792, 858,
    929, 1003, 1091, 1171, 1273, 1367, 1465, 1528, 1628, 1732, 1840, 1952, 2068, 2188, 2303, 2431,
    2563, 2699, 2809, 2953,
];
const M: [u16; 40] = [
    14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 362, 412, 450, 504, 560, 624, 666,
    711, 779, 857, 911, 997, 1059, 1125, 1190, 1264, 1370, 1452, 1538, 1628, 1722, 1809, 1911,
    1989, 2099, 2213, 2331,
];
const Q: [u16; 40] = [
    11, 20, 32, 46, 60, 74, 86, 108, 130, 151, 177, 203, 241, 258, 292, 322, 364, 394, 442, 482,
    509, 565, 611, 661, 715, 751, 805, 868, 908, 982, 1030, 1112, 1168, 1228, 1283, 1351, 1423,
    1499, 1579, 1663,
];
const H: [u16; 40] = [
    7, 14, 24, 34, 44, 58, 64, 84, 98, 119, 137, 155, 177, 194, 220, 250, 280, 310, 338, 382, 403,
    439, 461, 511, 535, 593, 625, 658, 698, 742, 790, 842, 898, 958, 983, 1051, 1093, 1139, 1219,
    1273,
];

/// Returns the capacity table for an error correction level.
fn capacities(ecc: Ecc) -> &'static [u16; 40] {
    match ecc {
        Ecc::L => &L,
        Ecc::M => &M,
        Ecc::Q => &Q,
        Ecc::H => &H,
    }
}

/// Returns the largest payload that fits in a version 40 symbol at `ecc`.
pub(crate) fn max_payload_bytes(ecc: Ecc) -> u16 {
    capacities(ecc)[39]
}

/// Smallest version whose byte-mode capacity at `ecc` holds `bytes` bytes.
///
/// Payloads beyond version 40 clamp to 40.
pub(crate) fn version(ecc: Ecc, bytes: usize) -> u8 {
    capacities(ecc)
        .iter()
        .position(|capacity| usize::from(*capacity) >= bytes)
        .map(|index| (index + 1) as u8)
        .unwrap_or(40)
}

/// Returns the side length of a QR symbol, in modules.
///
/// A module is one square of the symbol. The symbol is the smallest version
/// that holds `bytes` bytes at `ecc`. Payloads too large for version 40 use
/// version 40.
pub(crate) fn modules_per_side(ecc: Ecc, bytes: usize) -> u16 {
    21 + 4 * (u16::from(version(ecc, bytes)) - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Ecc;

    #[test]
    fn capacity_table_shape() {
        assert_eq!(capacities(Ecc::L)[0], 17);
        assert_eq!(capacities(Ecc::L)[39], 2953);
        assert_eq!(capacities(Ecc::H)[39], 1273);
        // Spot checks spread across each table.
        assert_eq!(capacities(Ecc::M)[1], 26);
        assert_eq!(capacities(Ecc::M)[9], 213);
    }

    #[test]
    fn v40_capacities_match_iso() {
        assert_eq!(max_payload_bytes(Ecc::L), 2953);
        assert_eq!(max_payload_bytes(Ecc::M), 2331);
        assert_eq!(max_payload_bytes(Ecc::Q), 1663);
        assert_eq!(max_payload_bytes(Ecc::H), 1273);
    }

    #[test]
    fn version_boundaries_and_clamp() {
        assert_eq!(version(Ecc::L, 17), 1);
        assert_eq!(version(Ecc::L, 18), 2);
        assert_eq!(version(Ecc::M, 2331), 40);
        assert_eq!(version(Ecc::M, 2332), 40);
        assert_eq!(modules_per_side(Ecc::M, 2), 21);
        assert_eq!(modules_per_side(Ecc::M, 5000), 177);
    }
}
