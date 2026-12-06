//! Measures text leaves: size requests, intrinsic sizes and line wrapping.
//!
//! Lengths count display cells, never bytes or code points. Wrapping is greedy
//! and splits words that are longer than the column count at character
//! boundaries.

use alloc::string::String;
use alloc::vec::Vec;

use unicode_width::UnicodeWidthChar;

use super::MeasuredText;
use super::TextFit;
use super::TextMeasure;
use super::TextStyle;
use super::display_width;
use crate::Profile;

/// The request a container makes of a leaf while sizing it.
pub(super) enum MeasureRequest {
    /// The narrowest the leaf can be without splitting inside a word.
    MinContent,
    /// The natural width without any wrapping.
    MaxContent,
    /// A definite width in dots.
    Definite(u16),
}

/// A width and height in printer dots.
pub(super) struct Size {
    /// Width in dots.
    pub width: u16,
    /// Height in dots.
    pub height: u32,
}

/// The inputs used to measure a text leaf.
pub(super) struct TextInput<'a> {
    /// Raw text content.
    pub content: &'a str,
    /// Width of one character cell in dots, before magnification.
    pub cell_width: u16,
    /// Distance between lines in dots.
    pub line_advance: u16,
    /// Whether the leaf is measured through a [`TextMeasure`].
    pub shaped: bool,
}

/// Measures a text leaf for one request.
pub(super) fn measure(text: &TextInput<'_>, style: &TextStyle, request: MeasureRequest) -> Size {
    let char_width = u32::from(text.cell_width) * u32::from(style.size[0]);
    let columns = match request {
        MeasureRequest::MaxContent => usize::MAX,
        MeasureRequest::MinContent => min_content_columns(text.content),
        MeasureRequest::Definite(width) => columns_for_width(width, char_width),
    };
    let lines = wrap(text, style, columns);
    Size {
        width: line_width(&lines, char_width),
        height: line_height(lines.len(), text.line_advance),
    }
}

/// Measures a shaped text leaf for one request.
///
/// The width is clamped to the fit: the grid for a content request and the
/// definite width otherwise. An unbreakable run therefore never becomes a fatal
/// grid error, and the adapter reports a shaped line wider than its box.
pub(super) fn measure_shaped(
    text: &TextInput<'_>,
    style: &TextStyle,
    profile: &Profile,
    measurer: &dyn TextMeasure,
    request: MeasureRequest,
    grid: u16,
) -> Size {
    let (fit, limit) = match request {
        MeasureRequest::MinContent => (TextFit::MinContent, grid),
        MeasureRequest::MaxContent => (TextFit::MaxContent, grid),
        MeasureRequest::Definite(width) => (TextFit::Width(width), width),
    };
    let measured = measurer.measure_shaped(text.content, style, profile, fit);
    let stride = shaped_stride(&measured, profile, style);
    let line_count = match request {
        MeasureRequest::MinContent => 1,
        MeasureRequest::MaxContent | MeasureRequest::Definite(_) => measured.lines.len().max(1),
    };
    Size {
        width: measured.width.min(limit),
        height: (line_count as u64 * u64::from(stride)).min(u64::from(u32::MAX)) as u32,
    }
}

/// Returns the line stride in dots for a shaped text leaf.
///
/// The stride at height magnification `n` is `n` times the size-one stride:
/// the larger of the one-line profile advance and the measurer's minimum
/// reserve, with a zero reserve treated as one dot. The measurer reports its
/// reserve times `n`, so dividing by `n` and rounding up recovers at least the
/// size-one reserve. Glyph images scale by `n`, so the box and its margins
/// scale with them, and the leaf's `line_height` and `line_box` are both this
/// stride. The result saturates at `u16::MAX`, the same way
/// `Profile::line_advance` does.
pub(super) fn shaped_stride(measured: &MeasuredText, profile: &Profile, style: &TextStyle) -> u16 {
    let scale = u32::from(style.size[1].clamp(1, 8));
    let reserve = u32::from(measured.line_height).div_ceil(scale);
    let stride = u32::from(profile.line_advance(style.font, 1)).max(reserve.max(1));
    stride.saturating_mul(scale).min(u32::from(u16::MAX)) as u16
}

/// Returns the line stride and line box in dots for a cell text leaf.
pub(super) fn cell_metrics(profile: &Profile, style: &TextStyle) -> (u16, u16) {
    let stride = profile.line_advance(style.font, style.size[1]);
    let box_height = (u32::from(profile.cell(style.font).height) * u32::from(style.size[1]))
        .min(u32::from(u16::MAX)) as u16;
    (stride, box_height)
}

/// Wraps a text leaf at `columns` character cells.
///
/// With wrapping off, each paragraph becomes one line, preserved byte for
/// byte, and `columns` is ignored.
pub(super) fn wrap(text: &TextInput<'_>, style: &TextStyle, columns: usize) -> Vec<String> {
    if style.wrap {
        wrap_paragraphs(text.content, columns.max(1))
    } else {
        split_paragraphs(text.content)
    }
}

/// Returns the wrap column count for a definite box width. At least one, so a
/// box narrower than one cell still holds a character.
pub(super) fn columns_for_width(width: u16, char_width: u32) -> usize {
    if char_width == 0 {
        return 1;
    }
    (u32::from(width) / char_width).max(1) as usize
}

/// Returns the wrap column count for min-content: the longest word, at least
/// one.
fn min_content_columns(content: &str) -> usize {
    content
        .split('\n')
        .flat_map(|paragraph| paragraph.split_whitespace())
        .map(display_width)
        .max()
        .unwrap_or(0)
        .max(1)
}

/// Returns the width of the widest line in dots.
fn line_width(lines: &[String], char_width: u32) -> u16 {
    let longest = lines
        .iter()
        .map(|line| display_width(line))
        .max()
        .unwrap_or(0);
    (longest as u64 * u64::from(char_width)).min(u64::from(u16::MAX)) as u16
}

/// Returns the height of `lines` lines in dots.
fn line_height(lines: usize, advance: u16) -> u32 {
    (lines as u64 * u64::from(advance)).min(u64::from(u32::MAX)) as u32
}

/// Splits text into paragraphs, preserving each one byte for byte.
fn split_paragraphs(content: &str) -> Vec<String> {
    content.split('\n').map(String::from).collect()
}

/// Wraps every paragraph at `columns` character cells, normalizing whitespace.
fn wrap_paragraphs(content: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in content.split('\n') {
        let mut words = paragraph.split_whitespace();
        let Some(first) = words.next() else {
            lines.push(String::new());
            continue;
        };
        let mut current = String::new();
        place_word(&mut current, first, columns, &mut lines);
        for word in words {
            place_word(&mut current, word, columns, &mut lines);
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    lines
}

/// Places one word on the current line, starting a new line when needed.
fn place_word(current: &mut String, word: &str, columns: usize, lines: &mut Vec<String>) {
    let word_width = display_width(word);
    let current_width = display_width(current);
    if word_width <= columns {
        if current.is_empty() {
            current.push_str(word);
        } else if current_width + 1 + word_width <= columns {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(core::mem::take(current));
            current.push_str(word);
        }
        return;
    }
    if !current.is_empty() {
        lines.push(core::mem::take(current));
    }
    // The byte index of the last positive-width character, the base of the
    // cluster that following zero-width marks modify.
    let mut last_base = None;
    for character in word.chars() {
        let character_bytes = character.len_utf8();
        current.push(character);
        if display_width(current) <= columns {
            if UnicodeWidthChar::width(character).unwrap_or(0) > 0 {
                last_base = Some(current.len() - character_bytes);
            }
            continue;
        }
        if UnicodeWidthChar::width(character).unwrap_or(0) > 0 {
            current.pop();
            if !current.is_empty() {
                lines.push(core::mem::take(current));
            }
            current.push(character);
            last_base = Some(0);
        } else if let Some(index) = last_base.filter(|&index| index > 0) {
            let tail = current.split_off(index);
            lines.push(core::mem::take(current));
            current.push_str(&tail);
            last_base = Some(0);
        }
        // With no head before the base, the single cluster stays on one line
        // even when it is wider than the columns.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_content_size_scales_with_magnification() {
        let input = TextInput {
            content: "AB",
            cell_width: 12,
            line_advance: 48,
            shaped: false,
        };
        let style = TextStyle {
            size: [2, 2],
            ..Default::default()
        };
        let size = measure(&input, &style, MeasureRequest::MaxContent);
        assert_eq!((size.width, size.height), (48, 48));
    }

    #[test]
    fn min_content_is_the_longest_word() {
        let input = TextInput {
            content: "a bb",
            cell_width: 12,
            line_advance: 30,
            shaped: false,
        };
        let size = measure(&input, &TextStyle::default(), MeasureRequest::MinContent);
        assert_eq!(size.width, 24);
    }

    #[test]
    fn definite_wraps_and_splits_long_words() {
        let body: String = "0123456789".repeat(6);
        let input = TextInput {
            content: &body,
            cell_width: 12,
            line_advance: 30,
            shaped: false,
        };
        let size = measure(&input, &TextStyle::default(), MeasureRequest::Definite(504));
        assert_eq!(size.height, 60);
    }

    #[test]
    fn wrap_false_keeps_one_line() {
        let body: String = "0123456789".repeat(6);
        let input = TextInput {
            content: &body,
            cell_width: 12,
            line_advance: 30,
            shaped: false,
        };
        let style = TextStyle {
            wrap: false,
            ..Default::default()
        };
        let size = measure(&input, &style, MeasureRequest::Definite(252));
        assert_eq!(size.height, 30);
    }

    struct ManyLines;

    impl TextMeasure for ManyLines {
        fn measure_shaped(
            &self,
            _text: &str,
            _style: &TextStyle,
            _profile: &Profile,
            _fit: TextFit,
        ) -> MeasuredText {
            MeasuredText {
                width: 12,
                lines: alloc::vec![String::new(); 2_000],
                line_height: 34,
            }
        }
    }

    #[test]
    fn a_shaped_height_past_u16_stays_exact() {
        use crate::profile::{Capabilities, Media, MediaKind, Protocol};

        let profile = Profile {
            id: String::from("test"),
            name: String::from("test"),
            vendor: String::new(),
            notes: String::new(),
            protocol: Protocol::EscPos,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: None,
                width_dots: Some(576),
            },
            fonts: Vec::new(),
            code_pages: Vec::new(),
            caps: Capabilities::default(),
        };
        let input = TextInput {
            content: "x",
            cell_width: 12,
            line_advance: 34,
            shaped: true,
        };
        let size = measure_shaped(
            &input,
            &TextStyle::default(),
            &profile,
            &ManyLines,
            MeasureRequest::Definite(576),
            576,
        );
        assert_eq!(size.height, 68_000);
    }

    #[test]
    fn long_words_never_overflow_without_a_single_cluster() {
        let alphabet = [
            'a', '©', '\u{FE0F}', '\u{200D}', '👨', '👩', 'ل', 'ا', '\u{0301}', '1', '\u{20E3}',
            '漢', '\u{00AD}', '🇯',
        ];
        proptest::proptest!(|(word in proptest::collection::vec(proptest::sample::select(alphabet.to_vec()), 1..40),
                               columns in 1usize..=7)| {
            let word: String = word.into_iter().collect();
            let wrapped = wrap_paragraphs(&word, columns);
            assert_eq!(wrapped.concat(), word);
            for line in &wrapped {
                assert!(
                    display_width(line) <= columns
                        || line.chars().filter(|c| UnicodeWidthChar::width(*c).unwrap_or(0) > 0).count() <= 1,
                    "line {line:?} is wider than {columns} without being one cluster"
                );
            }
        });
    }
}
