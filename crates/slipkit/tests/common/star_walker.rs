//! An independent StarPRNT stream walker used as a test oracle.
//!
//! The walker reads the bytes the encoder emits, checks every parameter against
//! the command specification, and sums the paper the printer advances. It does
//! not call the encoder, so it can disagree with it.

use std::collections::BTreeSet;

use slipkit_core::profile::{Profile, Protocol};

use super::advance::{
    BARCODE_HRI_LINE_DOTS, QR_DOT_PER_MODULE, RASTER_ROW_DOTS, STAR_LINE_DOTS, STAR_THREE_MM_DOTS,
};

/// What a completed walk found.
#[derive(Debug, Default)]
pub struct Walked {
    /// The number of commands the walk consumed, excluding text bytes.
    pub commands: usize,
    /// The paper advance in dots, excluding cuts and tear-off feeds.
    pub paper_dots: u32,
    /// The command names the walk consumed.
    pub seen: BTreeSet<&'static str>,
    /// The stream contained a cut or tear-off whose feed amount is unknown.
    pub cut_feed_unknown: bool,
}

/// The command names the walker accepts.
///
/// These are the commands the StarPRNT encoder emits. Any other control byte
/// is an error.
pub const WALKER_COMMANDS: &[&str] = &[
    "ESC @",
    "ESC z",
    "ESC q",
    "ESC $",
    "ESC p",
    "ESC R",
    "ESC E",
    "ESC F",
    "ESC -",
    "ESC 4",
    "ESC 5",
    "ESC i",
    "ESC RS F",
    "ESC GS a",
    "ESC GS t",
    "LF",
    "ESC I",
    "ESC a",
    "ESC GS S",
    "ESC GS X",
    "ESC GS y S 0",
    "ESC GS y S 1",
    "ESC GS y S 2",
    "ESC GS y D 2",
    "ESC GS y P",
    "ESC b",
    "ESC d",
    "ESC BEL",
];

/// The StarPRNT command names the SMCS emulator lists, for the walker's use.
///
/// This is the subset of the command tables in Command Emulator on SMCS
/// Information, Jun 18, 2018, that the walker needs, not the emulator's whole
/// list. The list covers more commands than the encoder emits. The freeze test
/// only requires every walker command to be present here or in [`EXTENSIONS`].
/// BEL and SUB appear separately in the emulator, and this list normalizes both
/// under `ESC BEL`.
pub const EMULATOR_COMMANDS: &[&str] = &[
    "LF",
    "ESC @",
    "ESC z",
    "ESC q",
    "ESC p",
    "ESC $",
    "ESC R",
    "ESC E",
    "ESC F",
    "ESC -",
    "ESC 4",
    "ESC 5",
    "ESC i",
    "ESC a",
    "ESC I",
    "ESC GS a",
    "ESC GS t",
    "ESC RS F",
    "ESC b",
    "ESC GS S",
    "ESC GS y S 0",
    "ESC GS y S 1",
    "ESC GS y S 2",
    "ESC GS y D 1",
    "ESC GS y D 2",
    "ESC GS y P",
    "ESC d",
    "ESC BEL",
    "ESC /",
    "ESC SP",
    "ESC &",
    "ESC %",
    "ESC l",
    "ESC Q",
    "HT",
    "ESC D",
    "ESC W",
    "ESC h",
    "ESC s",
    "ESC t",
    "ESC r",
    "ESC 0",
    "ESC J",
    "ESC C",
    "ESC C 0",
    "FF",
    "ESC K",
    "ESC L",
    "ESC k",
    "ESC X",
    "ESC GS =",
    "ESC GS A",
    "ESC GS R",
    "ESC GS c",
    "ESC GS P 0",
    "ESC GS P 1",
    "ESC GS P 2",
    "ESC GS P 3",
    "ESC GS P 4",
    "ESC GS P 5",
    "ESC GS P 6",
    "ESC GS P 7",
    "ESC GS P 8",
    "ESC GS ( L",
    "ESC GS ) L",
    "ESC GS x S 0",
    "ESC GS x S 1",
    "ESC GS x S 2",
    "ESC GS x S 3",
    "ESC GS x D",
    "ESC GS x P",
    "ESC GS ( k",
    "ESC ACK CAN",
    "ESC ?",
    "ESC GS #",
    "ESC RS a",
    "ESC ACK SOH",
    "ETB",
    "ESC RS E",
    "ESC GS ETX",
    "ESC GS ) I",
    "ESC RS d",
    "ESC RS r",
    "ESC RS R",
    "ESC GS ) U",
    "ESC GS B 0",
    "ESC GS B 1",
    "ESC GS B 2",
    "ESC GS B 3",
    "ESC M C",
    "ESC M D",
    "ESC M E",
    "ESC GS BEL",
    "ESC GS EM DC1",
    "ESC GS EM DC2",
];

/// Commands the emulator list lacks, each with the manual section that defines
/// it.
///
/// The SMCS emulator and the CloudPRNT path may not accept `ESC GS X` on the
/// SM-L series. That acceptance is an open hardware check. The command
/// specification lists the command as supported on SM-L200 and SM-L300 in
/// StarPRNT Command Specifications Rev 2.25, section 2.3.12, and Rev 4.20,
/// section 2.3.12.
pub const EXTENSIONS: &[(&str, &str)] = &[(
    "ESC GS X",
    "StarPRNT Command Specifications Rev 2.25 section 2.3.12; Rev 4.20 section 2.3.12",
)];

/// Byte-mode capacities of QR symbol versions 1 to 40 at error correction
/// level L.
///
/// These are an independent copy of the ISO/IEC 18004 table, transcribed from
/// StarPRNT Command Specifications Rev 4.20, Appendix 4, pages 237-240, Model 2
/// binary entries. The boundary test in `star_stream.rs` compares this table
/// with the encoder's table at every capacity, so a mistake in either table
/// fails the boundary test.
const L: [u16; 40] = [
    17, 32, 53, 78, 106, 134, 154, 192, 230, 271, 321, 367, 425, 458, 520, 586, 644, 718, 792, 858,
    929, 1003, 1091, 1171, 1273, 1367, 1465, 1528, 1628, 1732, 1840, 1952, 2068, 2188, 2303, 2431,
    2563, 2699, 2809, 2953,
];

/// Byte-mode capacities of QR symbol versions 1 to 40 at level M.
const M: [u16; 40] = [
    14, 26, 42, 62, 84, 106, 122, 152, 180, 213, 251, 287, 331, 362, 412, 450, 504, 560, 624, 666,
    711, 779, 857, 911, 997, 1059, 1125, 1190, 1264, 1370, 1452, 1538, 1628, 1722, 1809, 1911,
    1989, 2099, 2213, 2331,
];

/// Byte-mode capacities of QR symbol versions 1 to 40 at level Q.
const Q: [u16; 40] = [
    11, 20, 32, 46, 60, 74, 86, 108, 130, 151, 177, 203, 241, 258, 292, 322, 364, 394, 442, 482,
    509, 565, 611, 661, 715, 751, 805, 868, 908, 982, 1030, 1112, 1168, 1228, 1283, 1351, 1423,
    1499, 1579, 1663,
];

/// Byte-mode capacities of QR symbol versions 1 to 40 at level H.
const H: [u16; 40] = [
    7, 14, 24, 34, 44, 58, 64, 84, 98, 119, 137, 155, 177, 194, 220, 250, 280, 310, 338, 382, 403,
    439, 461, 511, 535, 593, 625, 658, 698, 742, 790, 842, 898, 958, 983, 1051, 1093, 1139, 1219,
    1273,
];

/// Returns the largest text magnification the profile accepts.
///
/// A limit of zero counts as unset and uses 8. StarPRNT clamps the result to 6,
/// matching [`Profile`]'s documented Star limit.
fn star_max_magnification(profile: &Profile) -> u8 {
    let limit = if profile.caps.max_magnification == 0 {
        8
    } else {
        profile.caps.max_magnification
    };
    limit.min(6)
}

/// A read position in a byte stream.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Cursor<'_> {
    /// Reads one byte or reports the position where the stream ends.
    fn byte(&mut self) -> Result<u8, String> {
        let index = self.at;
        let byte = *self
            .bytes
            .get(index)
            .ok_or_else(|| format!("truncated at {index}"))?;
        self.at += 1;
        Ok(byte)
    }

    /// Reads `count` bytes or reports the position where the stream ends.
    fn take(&mut self, count: usize) -> Result<&[u8], String> {
        let index = self.at;
        let end = index
            .checked_add(count)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| format!("truncated at {index}"))?;
        self.at = end;
        Ok(&self.bytes[index..end])
    }
}

/// Checks that `value` is within `low..=high`.
fn range(name: &str, value: u32, low: u32, high: u32) -> Result<u32, String> {
    if (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(format!("{name} {value} outside {low}..={high}"))
    }
}

/// Returns the number of bytes a PackBits stream expands to.
///
/// StarPRNT Command Specifications Rev 2.25, section 2.3.12 (`ESC GS X`), uses
/// three header forms. A header of 0 to 127 introduces `1 + header` literals, a
/// header of 128 does nothing, and a header of 129 to 255 introduces one byte
/// repeated `1 - header as i8` times.
fn unpack(stream: &[u8]) -> Result<usize, String> {
    let mut at = 0;
    let mut out = 0;
    while at < stream.len() {
        let header = stream[at];
        at += 1;
        match header {
            0..=127 => {
                let count = 1 + usize::from(header);
                if at + count > stream.len() {
                    return Err("literal run past the stream".into());
                }
                at += count;
                out += count;
            }
            0x80 => {}
            _ => {
                if at >= stream.len() {
                    return Err("repeat run past the stream".into());
                }
                at += 1;
                out += (1 - i32::from(header as i8)) as usize;
            }
        }
    }
    Ok(out)
}

/// Reports whether the check digit in `digits` matches the preceding digits.
///
/// The rightmost body digit has weight 3, the next weight 1, and the weights
/// alternate. The check digit is the value that makes the weighted sum a
/// multiple of 10. StarPRNT Command Specifications Rev 2.25, section 2.3.14
/// (`ESC b`), defines the UPC and EAN digit counts.
fn check_digit_ok(digits: &[u8]) -> bool {
    let body = &digits[..digits.len() - 1];
    let sum: u32 = body
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| u32::from(digit - b'0') * if index % 2 == 0 { 3 } else { 1 })
        .sum();
    (10 - sum % 10) % 10 == u32::from(digits[digits.len() - 1] - b'0')
}

/// Checks the barcode data against the symbology rules.
///
/// The UPC and EAN digit counts and the Code 39 alphabet come from StarPRNT
/// Command Specifications Rev 2.25, section 2.3.14 (`ESC b`). The even ITF
/// digit count and the Code 128 set prefix are the encoder's own rules.
fn barcode_data(kind: u8, data: &[u8]) -> Result<(), String> {
    if data.iter().any(|byte| !(0x20..0x7f).contains(byte)) {
        return Err("barcode data is not printable".into());
    }
    let digits = data.iter().all(u8::is_ascii_digit);
    let ok = match kind {
        1 => digits && (data.len() == 11 || (data.len() == 12 && check_digit_ok(data))),
        2 => digits && (data.len() == 7 || (data.len() == 8 && check_digit_ok(data))),
        3 => digits && (data.len() == 12 || (data.len() == 13 && check_digit_ok(data))),
        4 => {
            !data.is_empty()
                && data.iter().all(|byte| {
                    byte.is_ascii_digit() || byte.is_ascii_uppercase() || b" $%+-./".contains(byte)
                })
        }
        5 => digits && !data.is_empty() && data.len().is_multiple_of(2),
        6 => (data.starts_with(b"%7") || data.starts_with(b"%8")) && data.len() > 2,
        _ => false,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("barcode {kind} data {data:?}"))
    }
}

/// Walks `bytes` as a StarPRNT stream for `profile`.
///
/// The walker checks each command against the parameter ranges in StarPRNT
/// Command Specifications Rev 2.25 and sums the paper advance. Text bytes pass
/// through without a command name because the code page layer on the printer
/// prints them.
///
/// # Errors
///
/// Returns an error when the profile is not StarPRNT, when the stream ends
/// inside a command, when a command parameter is outside its documented range,
/// when a payload length does not match its header, when a barcode payload does
/// not fit its symbology, or when a control byte is not a command the encoder
/// emits.
pub fn walk(bytes: &[u8], profile: &Profile) -> Result<Walked, String> {
    if profile.protocol != Protocol::StarPrnt {
        return Err("not a StarPRNT profile".into());
    }
    let max_magnification = u32::from(star_max_magnification(profile));
    let max_qr_version = if profile.caps.max_qr_version == 0 {
        40
    } else {
        profile.caps.max_qr_version
    };
    let mut cursor = Cursor { bytes, at: 0 };
    let mut walked = Walked::default();
    let mut pitch = STAR_LINE_DOTS;
    let mut ecc = 0_u8;
    let mut module = 3_u8;
    let mut qr: Option<(u8, u8, usize)> = None;
    while cursor.at < bytes.len() {
        let at = cursor.at;
        let byte = cursor.byte()?;
        let name: &'static str = match byte {
            0x0a => {
                walked.paper_dots += pitch;
                "LF"
            }
            0x1b => {
                let command = cursor.byte()?;
                match command {
                    b'@' => {
                        // ESC @ clears the QR settings along with the rest of
                        // the printer state.
                        pitch = STAR_LINE_DOTS;
                        ecc = 0;
                        module = 3;
                        qr = None;
                        "ESC @"
                    }
                    b'z' => {
                        pitch = match cursor.byte()? {
                            0 => STAR_THREE_MM_DOTS,
                            1 => STAR_LINE_DOTS,
                            n => return Err(format!("ESC z {n}")),
                        };
                        "ESC z"
                    }
                    b'q' => "ESC q",
                    b'p' => "ESC p",
                    b'$' => {
                        range("ESC $", cursor.byte()?.into(), 0, 0)?;
                        "ESC $"
                    }
                    b'R' => {
                        let n = cursor.byte()?;
                        if !matches!(n, 0..=14 | 48..=57 | 64 | 65..=69) {
                            return Err(format!("ESC R {n}"));
                        }
                        "ESC R"
                    }
                    b'E' => "ESC E",
                    b'F' => "ESC F",
                    b'4' => "ESC 4",
                    b'5' => "ESC 5",
                    b'-' => {
                        range("ESC -", cursor.byte()?.into(), 0, 1)?;
                        "ESC -"
                    }
                    b'i' => {
                        range("ESC i n1", cursor.byte()?.into(), 0, max_magnification - 1)?;
                        range("ESC i n2", cursor.byte()?.into(), 0, max_magnification - 1)?;
                        "ESC i"
                    }
                    b'I' => {
                        walked.paper_dots += range("ESC I", cursor.byte()?.into(), 1, 255)?;
                        "ESC I"
                    }
                    b'a' => {
                        walked.paper_dots += range("ESC a", cursor.byte()?.into(), 1, 127)? * pitch;
                        "ESC a"
                    }
                    b'd' => {
                        // 116 feeds to the tear bar and appears only in Rev
                        // 4.20, section 2.3.9.
                        let n = cursor.byte()?;
                        if !matches!(n, 0..=3 | 116) {
                            return Err(format!("ESC d {n}"));
                        }
                        walked.cut_feed_unknown = true;
                        "ESC d"
                    }
                    0x07 => {
                        range("ESC BEL n1", cursor.byte()?.into(), 1, 127)?;
                        range("ESC BEL n2", cursor.byte()?.into(), 1, 127)?;
                        let device = cursor.byte()?;
                        if device != 0x07 && device != 0x1a {
                            return Err(format!("ESC BEL device {device:#04x}"));
                        }
                        "ESC BEL"
                    }
                    b'b' => {
                        let n1 = range("ESC b n1", cursor.byte()?.into(), 1, 6)? as u8;
                        let n2 = range("ESC b n2", cursor.byte()?.into(), 1, 2)? as u8;
                        let max_n3 = if matches!(n1, 4 | 5) { 9 } else { 3 };
                        range("ESC b n3", cursor.byte()?.into(), 1, max_n3)?;
                        let n4 = range("ESC b n4", cursor.byte()?.into(), 1, 255)?;
                        let start = cursor.at;
                        let end = cursor.bytes[start..]
                            .iter()
                            .position(|byte| *byte == 0x1e)
                            .ok_or("barcode without RS")?
                            + start;
                        barcode_data(n1, &cursor.bytes[start..end])?;
                        cursor.at = end + 1;
                        walked.paper_dots += n4 + if n2 == 2 { BARCODE_HRI_LINE_DOTS } else { 0 };
                        "ESC b"
                    }
                    0x1e => match cursor.byte()? {
                        b'F' => {
                            range("ESC RS F", cursor.byte()?.into(), 0, 1)?;
                            "ESC RS F"
                        }
                        n => return Err(format!("ESC RS {n:#04x} at {at}")),
                    },
                    0x1d => match cursor.byte()? {
                        b'a' => {
                            range("ESC GS a", cursor.byte()?.into(), 0, 2)?;
                            "ESC GS a"
                        }
                        b't' => {
                            let slot = cursor.byte()?;
                            if !profile.code_pages.iter().any(|page| page.slot == slot) {
                                return Err(format!("code page slot {slot}"));
                            }
                            "ESC GS t"
                        }
                        b'S' => {
                            range("ESC GS S m", cursor.byte()?.into(), 1, 1)?;
                            let width = range(
                                "ESC GS S x",
                                u32::from(u16::from_le_bytes([cursor.byte()?, cursor.byte()?])),
                                1,
                                128,
                            )?;
                            let max_height = if profile.id == "SM-L200" || profile.id == "SM-L300" {
                                3200
                            } else {
                                65535
                            };
                            let height = range(
                                "ESC GS S y",
                                u32::from(u16::from_le_bytes([cursor.byte()?, cursor.byte()?])),
                                1,
                                max_height,
                            )?;
                            range("ESC GS S n", cursor.byte()?.into(), 0, 0)?;
                            cursor.take((width * height) as usize)?;
                            walked.paper_dots += height * RASTER_ROW_DOTS;
                            "ESC GS S"
                        }
                        b'X' => {
                            range("ESC GS X m", cursor.byte()?.into(), 1, 1)?;
                            let width = range(
                                "ESC GS X x",
                                u32::from(u16::from_le_bytes([cursor.byte()?, cursor.byte()?])),
                                1,
                                128,
                            )?;
                            let height = range(
                                "ESC GS X y",
                                u32::from(u16::from_le_bytes([cursor.byte()?, cursor.byte()?])),
                                1,
                                800,
                            )?;
                            let length = u32::from_le_bytes([
                                cursor.byte()?,
                                cursor.byte()?,
                                cursor.byte()?,
                                cursor.byte()?,
                            ]);
                            range("ESC GS X n", cursor.byte()?.into(), 0, 0)?;
                            let stream = cursor.take(length as usize)?;
                            let unpacked = unpack(stream)?;
                            if unpacked != (width * height) as usize {
                                return Err(format!(
                                    "ESC GS X unpacks to {unpacked}, header says {}",
                                    width * height
                                ));
                            }
                            walked.paper_dots += height * RASTER_ROW_DOTS;
                            "ESC GS X"
                        }
                        b'y' => match cursor.byte()? {
                            b'S' => match cursor.byte()? {
                                b'0' => {
                                    range("QR model", cursor.byte()?.into(), 2, 2)?;
                                    "ESC GS y S 0"
                                }
                                b'1' => {
                                    ecc = range("QR ecc", cursor.byte()?.into(), 0, 3)? as u8;
                                    "ESC GS y S 1"
                                }
                                b'2' => {
                                    module =
                                        range("QR cell size", cursor.byte()?.into(), 1, 8)? as u8;
                                    "ESC GS y S 2"
                                }
                                n => return Err(format!("ESC GS y S {n:#04x}")),
                            },
                            b'D' => match cursor.byte()? {
                                b'2' => {
                                    range("QR block count", cursor.byte()?.into(), 1, 1)?;
                                    range("QR data type", cursor.byte()?.into(), 3, 3)?;
                                    let length = range(
                                        "QR byte count",
                                        u32::from(u16::from_le_bytes([
                                            cursor.byte()?,
                                            cursor.byte()?,
                                        ])),
                                        1,
                                        7089,
                                    )?;
                                    cursor.take(length as usize)?;
                                    qr = Some((ecc, module, length as usize));
                                    "ESC GS y D 2"
                                }
                                n => return Err(format!("ESC GS y D {n:#04x}")),
                            },
                            b'P' => {
                                let (ecc, module, length) = qr.ok_or("ESC GS y P without data")?;
                                let table = match ecc {
                                    0 => &L,
                                    1 => &M,
                                    2 => &Q,
                                    _ => &H,
                                };
                                let version = table
                                    .iter()
                                    .position(|capacity| usize::from(*capacity) >= length)
                                    .ok_or("QR payload too large")?
                                    + 1;
                                if version > usize::from(max_qr_version) {
                                    return Err(format!(
                                        "QR version {version} above {}",
                                        max_qr_version
                                    ));
                                }
                                let cells = 21 + 4 * (version as u32 - 1);
                                walked.paper_dots += u32::from(module) * cells * QR_DOT_PER_MODULE;
                                "ESC GS y P"
                            }
                            n => return Err(format!("ESC GS y {n:#04x}")),
                        },
                        n => return Err(format!("ESC GS {n:#04x} at {at}")),
                    },
                    n => return Err(format!("ESC {n:#04x} at {at}")),
                }
            }
            0x20..=0xff if byte != 0x7f => continue,
            _ => return Err(format!("stray control byte {byte:#04x} at {at}")),
        };
        walked.commands += 1;
        walked.seen.insert(name);
    }
    Ok(walked)
}
