//! Measures text leaves: size requests, intrinsic sizes and line wrapping.
//!
//! Lengths count characters, never bytes. Wrapping is greedy and splits words
//! that are longer than the column count at character boundaries.

use alloc::string::String;
use alloc::vec::Vec;

use super::TextStyle;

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
    pub height: u16,
}

/// The inputs used to measure a text leaf.
pub(super) struct TextInput<'a> {
    /// Raw text content.
    pub content: &'a str,
    /// Width of one character cell in dots, before magnification.
    pub cell_width: u16,
    /// Distance between lines in dots.
    pub line_advance: u16,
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
        .map(|word| word.chars().count())
        .max()
        .unwrap_or(0)
        .max(1)
}

/// Returns the width of the widest line in dots.
fn line_width(lines: &[String], char_width: u32) -> u16 {
    let longest = lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0);
    (longest as u64 * u64::from(char_width)).min(u64::from(u16::MAX)) as u16
}

/// Returns the height of `lines` lines in dots.
fn line_height(lines: usize, advance: u16) -> u16 {
    (lines as u64 * u64::from(advance)).min(u64::from(u16::MAX)) as u16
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
    let word_len = word.chars().count();
    let current_len = current.chars().count();
    if word_len <= columns {
        let needed = if current_len == 0 {
            word_len
        } else {
            current_len + 1 + word_len
        };
        if needed <= columns {
            if current_len > 0 {
                current.push(' ');
            }
            current.push_str(word);
        } else {
            lines.push(core::mem::take(current));
            current.push_str(word);
        }
        return;
    }
    if current_len > 0 {
        lines.push(core::mem::take(current));
    }
    let mut chunk = 0;
    for character in word.chars() {
        current.push(character);
        chunk += 1;
        if chunk == columns {
            lines.push(core::mem::take(current));
            chunk = 0;
        }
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
        };
        let style = TextStyle {
            wrap: false,
            ..Default::default()
        };
        let size = measure(&input, &style, MeasureRequest::Definite(252));
        assert_eq!(size.height, 30);
    }
}
