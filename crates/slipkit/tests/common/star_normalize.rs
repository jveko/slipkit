//! The encoder's state folding, applied to both sides of the round-trip property.

use slipkit_core::Profile;
use slipkit_core::protocol::Op;

/// The largest count one vertical or line feed command carries.
const CHUNK: u32 = 255;
/// The largest line count one `ESC a` command carries.
const LINES: u32 = 127;

/// Rewrites `ops` so two operation streams that print the same paper match.
///
/// The StarPRNT encoder folds line spacing and motion units into the feed
/// commands that follow them, and drops the operations that only set state.
/// Folding both sides the same way leaves the printed result to compare.
pub fn normalize(profile: &Profile, ops: &[Op]) -> Vec<Op> {
    let dpi = u32::from(profile.dpi());
    let native = u32::from(profile.native_line_advance());
    let mut vertical = dpi;
    let mut advance = native;
    let mut out: Vec<Op> = Vec::new();
    for op in ops {
        match op {
            Op::Init => {
                vertical = dpi;
                advance = native;
                out.push(Op::Init);
            }
            Op::MotionUnits {
                vertical: units, ..
            } => {
                vertical = if *units == 0 { dpi } else { u32::from(*units) };
            }
            Op::LineSpacing(units) => advance = motion_dots(*units, vertical, dpi),
            Op::LineSpacingDefault => advance = native,
            Op::LineFeed => {
                if advance == native {
                    out.push(Op::LineFeed);
                } else {
                    push_dots(&mut out, advance);
                }
            }
            Op::FeedLines(lines) => {
                if *lines > 0 {
                    if advance == native {
                        push_lines(&mut out, u32::from(*lines));
                    } else {
                        push_dots(&mut out, u32::from(*lines) * advance);
                    }
                }
            }
            Op::FeedDots(units) => {
                if *units > 0 {
                    push_dots(&mut out, motion_dots(*units, vertical, dpi));
                }
            }
            Op::Text(text) => {
                if !text.is_empty() {
                    match out.last_mut() {
                        Some(Op::Text(last)) => last.push_str(text),
                        _ => out.push(Op::Text(text.clone())),
                    }
                }
            }
            Op::KanjiMode(on) => {
                if !matches!(out.last(), Some(Op::KanjiMode(last)) if last == on) {
                    out.push(Op::KanjiMode(*on));
                }
            }
            _ => out.push(op.clone()),
        }
    }
    out
}

/// Converts motion units to dots, rounding half up.
fn motion_dots(units: u8, vertical: u32, dpi: u32) -> u32 {
    (u32::from(units) * dpi + vertical / 2) / vertical
}

/// Appends `dots` as dot feeds of at most one command each.
fn push_dots(out: &mut Vec<Op>, dots: u32) {
    let mut left = dots;
    while left > 0 {
        let chunk = left.min(CHUNK) as u8;
        out.push(Op::FeedDots(chunk));
        left -= u32::from(chunk);
    }
}

/// Appends `lines` as line feeds of at most one command each.
fn push_lines(out: &mut Vec<Op>, lines: u32) {
    let mut left = lines;
    while left > 0 {
        let chunk = left.min(LINES) as u8;
        out.push(Op::FeedLines(chunk));
        left -= u32::from(chunk);
    }
}
