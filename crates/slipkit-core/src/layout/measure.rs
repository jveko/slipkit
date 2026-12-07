//! Measures text leaves: size requests, intrinsic sizes and line wrapping.
//!
//! Lengths count display cells, never bytes or code points. Wrapping is greedy
//! and follows the Unicode line-breaking rules, UAX #14. Space collapse is
//! independent of the breaks, so a run of ordinary spaces between characters
//! prints as one space and leading and trailing runs are dropped. A run with
//! no permitted break that is wider than the column count overflows its line;
//! the drawing caller reports the line wider than its box and the document
//! fails. A leaf whose `overflow` clips or ellipsizes is cut to its column
//! count instead, so its line fits.

use alloc::string::String;
use alloc::vec::Vec;

use super::MeasuredText;
use super::TextFit;
use super::TextMeasure;
use super::TextStyle;
use super::display_width;
use super::linebreak;
use crate::Profile;
use crate::model::Overflow;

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
        MeasureRequest::MinContent => match style.overflow {
            Some(Overflow::Clip) => min_content_clip_columns(text.content),
            Some(Overflow::Ellipsis) => 3,
            _ => min_content_columns(text.content),
        },
        MeasureRequest::Definite(width) => columns_for_width(width, char_width, style.overflow),
    };
    let (lines, _) = wrap_with_flag(text, style, columns);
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
    if matches!(request, MeasureRequest::MinContent)
        && let Some(overflow @ (Overflow::Clip | Overflow::Ellipsis)) = style.overflow
    {
        let probe = match overflow {
            Overflow::Clip => linebreak::graphemes(text.content).next().unwrap_or(""),
            _ => "...",
        };
        let measured = measurer.measure_shaped(probe, style, profile, TextFit::MaxContent);
        let stride = shaped_stride(&measured, profile, style);
        return Size {
            width: measured.width.min(grid).max(1),
            height: u32::from(stride),
        };
    }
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

/// Trims every shaped line that does not fit `width` dots.
///
/// Only a clip or ellipsis overflow trims; every other style returns the lines
/// unchanged. A clip keeps the longest logical grapheme prefix that measures
/// to fit, with no marker. An ellipsis keeps the longest prefix that leaves
/// room for `...`, trims collapsible spaces before the marker, and falls back
/// to `..`, `.` or the empty string when the marker does not fit. The search
/// is a binary search over grapheme boundaries that accepts a boundary only
/// after measuring its candidate and finding it fits, so the returned line was
/// measured to fit even when the measurer is not monotonic in prefix length.
/// Longest-ness is then best effort, as the measurer contract does not promise
/// monotonicity.
pub(super) fn trim_shaped_lines(
    lines: Vec<String>,
    style: &TextStyle,
    profile: &Profile,
    measurer: &dyn TextMeasure,
    width: u16,
) -> (Vec<String>, bool) {
    let overflow = match style.overflow {
        Some(overflow @ (Overflow::Clip | Overflow::Ellipsis)) => overflow,
        _ => return (lines, false),
    };
    let mut truncated = false;
    let lines = lines
        .into_iter()
        .map(|line| {
            if shaped_width(&line, style, profile, measurer) <= width {
                return line;
            }
            truncated = true;
            trim_shaped_line(&line, overflow, style, profile, measurer, width)
        })
        .collect();
    (lines, truncated)
}

/// Returns one shaped line trimmed to fit `width` dots.
fn trim_shaped_line(
    line: &str,
    overflow: Overflow,
    style: &TextStyle,
    profile: &Profile,
    measurer: &dyn TextMeasure,
    width: u16,
) -> String {
    let bounds = grapheme_bounds(line);
    match overflow {
        Overflow::Clip => {
            let count = longest_fitting(bounds.len() - 1, |count| {
                shaped_width(&line[..bounds[count]], style, profile, measurer) <= width
            });
            String::from(&line[..bounds[count]])
        }
        Overflow::Ellipsis => {
            for marker in ["...", "..", "."] {
                if shaped_width(marker, style, profile, measurer) > width {
                    continue;
                }
                let count = longest_fitting(bounds.len() - 1, |count| {
                    let candidate = marked_prefix(line, &bounds, count, marker);
                    shaped_width(&candidate, style, profile, measurer) <= width
                });
                return marked_prefix(line, &bounds, count, marker);
            }
            String::new()
        }
        _ => String::from(line),
    }
}

/// Returns `count` graphemes of `line`, without trailing collapsible spaces,
/// followed by `marker`.
fn marked_prefix(line: &str, bounds: &[usize], count: usize, marker: &str) -> String {
    let kept = linebreak::trim_end(&line[..bounds[count]]);
    let mut out = String::with_capacity(kept.len() + marker.len());
    out.push_str(kept);
    out.push_str(marker);
    out
}

/// Returns the longest of `0..=count` accepted by `fits`.
///
/// The range is halved and a boundary is kept only after `fits` accepted it, so
/// the result was measured to fit even when `fits` is not monotonic in prefix
/// length. Zero is returned without a call only when no boundary fitted: a clip
/// then keeps the empty prefix, and an ellipsis has already measured its marker
/// against the box.
fn longest_fitting(count: usize, fits: impl Fn(usize) -> bool) -> usize {
    let mut low = 0;
    let mut high = count;
    while low < high {
        let middle = (low + high).div_ceil(2);
        if fits(middle) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}

/// Returns the byte end of every grapheme prefix of `text`, starting at zero.
fn grapheme_bounds(text: &str) -> Vec<usize> {
    let mut bounds = Vec::new();
    let mut end = 0;
    bounds.push(end);
    for grapheme in linebreak::graphemes(text) {
        end += grapheme.len();
        bounds.push(end);
    }
    bounds
}

/// Measures one shaped line at its natural width.
fn shaped_width(
    text: &str,
    style: &TextStyle,
    profile: &Profile,
    measurer: &dyn TextMeasure,
) -> u16 {
    measurer
        .measure_shaped(text, style, profile, TextFit::MaxContent)
        .width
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

/// Wraps a text leaf at `columns` character cells and reports whether any
/// line was cut.
///
/// With wrapping off, each paragraph becomes one line, preserved byte for
/// byte, except that a line wider than `columns` is cut or ellipsized when
/// `style.overflow` asks for it.
pub(super) fn wrap_with_flag(
    text: &TextInput<'_>,
    style: &TextStyle,
    columns: usize,
) -> (Vec<String>, bool) {
    if style.wrap {
        return (wrap_paragraphs(text.content, columns.max(1)), false);
    }
    let mut truncated = false;
    let lines = split_paragraphs(text.content)
        .into_iter()
        .map(|line| {
            let (line, cut) = truncate_line(line, style.overflow, columns);
            truncated |= cut;
            line
        })
        .collect();
    (lines, truncated)
}

/// Cuts one paragraph to `columns` cells when `overflow` asks for it.
///
/// The flag is true when the line printed differs from the content. A clip
/// keeps the longest grapheme prefix that fits. An ellipsis keeps the longest
/// prefix that leaves room for three periods, trims collapsible spaces at its
/// end, and appends the marker. With fewer than three cells it prints the
/// periods that fit. A line that already fits is returned unchanged, so every
/// other overflow value leaves the paragraph byte for byte.
fn truncate_line(line: String, overflow: Option<Overflow>, columns: usize) -> (String, bool) {
    if columns == usize::MAX {
        return (line, false);
    }
    match overflow {
        Some(Overflow::Clip) => {
            let kept = fitting_prefix(&line, columns);
            if kept.len() == line.len() {
                (line, false)
            } else {
                (String::from(kept), true)
            }
        }
        Some(Overflow::Ellipsis) => {
            if display_width(&line) <= columns {
                return (line, false);
            }
            if columns < 3 {
                return (String::from(&"..."[..columns]), true);
            }
            let kept = linebreak::trim_end(fitting_prefix(&line, columns - 3));
            let mut out = String::with_capacity(kept.len() + 3);
            out.push_str(kept);
            out.push_str("...");
            (out, true)
        }
        _ => (line, false),
    }
}

/// Returns the longest grapheme prefix of `text` that fits `columns` cells.
fn fitting_prefix(text: &str, columns: usize) -> &str {
    let mut width = 0usize;
    let mut end = 0usize;
    for grapheme in linebreak::graphemes(text) {
        let Some(next) = width.checked_add(display_width(grapheme)) else {
            break;
        };
        if next > columns {
            break;
        }
        width = next;
        end += grapheme.len();
    }
    &text[..end]
}

/// Returns the wrap column count for a definite box width.
///
/// A clip or ellipsis box narrower than one magnified cell holds zero columns,
/// so its line is empty and the truncation is reported. Every other style keeps
/// at least one column, so a box narrower than one cell still holds a character
/// and its existing error stays.
pub(super) fn columns_for_width(width: u16, char_width: u32, overflow: Option<Overflow>) -> usize {
    if char_width == 0 {
        return 1;
    }
    let columns = u32::from(width) / char_width;
    match overflow {
        Some(Overflow::Clip | Overflow::Ellipsis) => columns as usize,
        _ => columns.max(1) as usize,
    }
}

/// Returns the wrap column count for min-content: the widest piece, at least
/// one.
fn min_content_columns(content: &str) -> usize {
    content
        .split('\n')
        .map(|paragraph| {
            let normalized = linebreak::collapse_spaces(paragraph);
            linebreak::line_chunks(&normalized)
                .map(|chunk| display_width(chunk.text))
                .max()
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(0)
        .max(1)
}

/// Returns the min-content column count under a clip: the first grapheme
/// cluster, at least one cell.
fn min_content_clip_columns(content: &str) -> usize {
    linebreak::graphemes(content)
        .next()
        .map(display_width)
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

/// Wraps every paragraph at `columns` character cells.
///
/// Each paragraph is normalized with [`linebreak::collapse_spaces`], then
/// walked as pieces between the positions where the Unicode line-breaking
/// rules allow a break.
fn wrap_paragraphs(content: &str, columns: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in content.split('\n') {
        let normalized = linebreak::collapse_spaces(paragraph);
        let mut current = String::new();
        for chunk in linebreak::line_chunks(&normalized) {
            place_chunk(
                &mut current,
                chunk.text,
                chunk.space_before,
                columns,
                &mut lines,
            );
        }
        if current.is_empty() {
            lines.push(String::new());
        } else {
            lines.push(linebreak::trim_end(&current).into());
        }
    }
    lines
}

/// Places one piece on the current line, splitting it when it cannot fit.
fn place_chunk(
    current: &mut String,
    chunk: &str,
    space_before: bool,
    columns: usize,
    lines: &mut Vec<String>,
) {
    let separator = usize::from(space_before && !current.is_empty());
    if display_width(current) + separator + display_width(chunk) <= columns {
        if separator == 1 {
            current.push(' ');
        }
        current.push_str(chunk);
        return;
    }
    if !current.is_empty() {
        lines.push(linebreak::trim_end(current).into());
        current.clear();
    }
    if display_width(chunk) <= columns {
        current.push_str(chunk);
        return;
    }
    split_piece(current, chunk, columns, lines);
}

/// Splits a piece wider than the line at its permitted grapheme boundaries.
fn split_piece(current: &mut String, chunk: &str, columns: usize, lines: &mut Vec<String>) {
    let mut run_start = 0;
    let mut offset = 0;
    let mut previous = None;
    for cluster in linebreak::graphemes(chunk) {
        if let Some(previous) = previous {
            let first = cluster.chars().next().unwrap_or('\0');
            if !linebreak::joins(previous, first) {
                place_run(current, &chunk[run_start..offset], columns, lines);
                run_start = offset;
            }
        }
        previous = cluster.chars().last();
        offset += cluster.len();
    }
    if run_start < chunk.len() {
        place_run(current, &chunk[run_start..], columns, lines);
    }
}

/// Places one unbreakable run, letting a trailing space hang.
fn place_run(current: &mut String, run: &str, columns: usize, lines: &mut Vec<String>) {
    if current.is_empty() {
        current.push_str(run);
        return;
    }
    let run_width = display_width(linebreak::trim_end(run));
    if display_width(current) + run_width <= columns {
        current.push_str(run);
        return;
    }
    lines.push(linebreak::trim_end(current).into());
    current.clear();
    current.push_str(run);
}

#[cfg(test)]
mod tests {
    use super::*;
    use unicode_width::UnicodeWidthChar;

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
            overflow: None,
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
            overflow: None,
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
            aliases: Vec::new(),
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
    fn a_no_break_space_does_not_wrap() {
        let lines = wrap_paragraphs("Harga Rp\u{A0}12.500 total", 12);
        assert_eq!(lines, ["Harga", "Rp\u{A0}12.500", "total"]);
        assert!(lines[1].contains('\u{A0}'));
        assert!(!lines[1].contains(' '));
    }

    #[test]
    fn an_ideographic_space_keeps_two_cells() {
        let lines = wrap_paragraphs("a\u{3000}b", 3);
        assert_eq!(lines, ["a\u{3000}", "b"]);
        assert!(lines[0].contains('\u{3000}'));
        assert!(!lines[0].contains(' '));
        assert_eq!(display_width(&lines[0]), 3);
    }

    #[test]
    fn a_hyphen_is_a_break_opportunity() {
        assert_eq!(wrap_paragraphs("abc-def", 5), ["abc-", "def"]);
    }

    #[test]
    fn min_content_values() {
        assert_eq!(min_content_columns("Rp\u{A0}12.500"), 9);
        assert_eq!(min_content_columns("漢字"), 2);
        assert_eq!(min_content_columns("Total : 5"), 7);
        assert_eq!(min_content_columns(""), 1);
    }

    #[test]
    fn a_no_break_space_splits_between_digits() {
        assert_eq!(
            wrap_paragraphs("Rp\u{A0}12.500", 3),
            ["R", "p\u{A0}1", "2.5", "00"]
        );
        assert_eq!(
            wrap_paragraphs("Rp\u{A0}12.500", 2),
            ["R", "p\u{A0}1", "2.", "50", "0"]
        );
    }

    #[test]
    fn a_glued_run_backtracks() {
        assert_eq!(wrap_paragraphs("abcd\u{A0}e", 5), ["abc", "d\u{A0}e"]);
    }

    #[test]
    fn a_no_break_run_overflows() {
        assert_eq!(wrap_paragraphs("a\u{A0}b", 2), ["a\u{A0}b"]);
    }

    #[test]
    fn a_hanging_space_stays() {
        assert_eq!(wrap_paragraphs("Total : 5", 5), ["Total", ": 5"]);
        assert_eq!(wrap_paragraphs("foo !", 3), ["foo", "!"]);
        assert_eq!(wrap_paragraphs("foo !", 5), ["foo !"]);
        assert_eq!(wrap_paragraphs("Prix :", 4), ["Prix", ":"]);
    }

    #[test]
    fn total_spaces_collapse_before_punctuation() {
        assert_eq!(wrap_paragraphs("Total    : 5", 40), ["Total : 5"]);
    }

    #[test]
    fn a_word_joiner_glues() {
        assert_eq!(wrap_paragraphs("ab\u{2060}cd", 2), ["a", "b\u{2060}c", "d"]);
    }

    #[test]
    fn a_combining_mark_stays_with_its_base() {
        assert_eq!(wrap_paragraphs("a\u{0301}b", 1), ["a\u{0301}", "b"]);
    }

    #[test]
    fn a_zwj_joins() {
        assert_eq!(wrap_paragraphs("a\u{200D}b", 1), ["a\u{200D}b"]);
    }

    #[test]
    fn a_space_before_a_word_joiner_is_refused() {
        assert_eq!(wrap_paragraphs("foo \u{2060}!", 3), ["fo", "o \u{2060}!"]);
    }

    #[test]
    fn a_control_is_a_combining_mark_class_boundary() {
        assert_eq!(wrap_paragraphs("a\u{1}b", 1), ["a\u{1}", "b"]);
    }

    #[test]
    fn a_single_cluster_may_overflow() {
        assert_eq!(wrap_paragraphs("漢", 1), ["漢"]);
    }

    #[test]
    fn a_500_character_word_splits_and_prints() {
        let word = "0123456789".repeat(50);
        let lines = wrap_paragraphs(&word, 20);
        assert_eq!(lines.concat(), word);
        assert_eq!(lines.len(), 25);
        for line in &lines {
            assert_eq!(display_width(line), 20);
        }
    }

    #[test]
    fn a_plain_ascii_paragraph_wraps() {
        assert_eq!(
            wrap_paragraphs("The quick brown fox jumps over the lazy dog", 20),
            ["The quick brown fox", "jumps over the lazy", "dog"]
        );
        assert_eq!(wrap_paragraphs("abc de", 6), ["abc de"]);
    }

    /// Whether `line` holds a boundary an emergency split may use.
    fn has_permitted_break(line: &str) -> bool {
        use crate::layout::linebreak::{graphemes, joins};

        let mut clusters = graphemes(line);
        let Some(mut previous) = clusters.next().and_then(|cluster| cluster.chars().last()) else {
            return false;
        };
        for cluster in clusters {
            let Some(first) = cluster.chars().next() else {
                continue;
            };
            if !joins(previous, first) {
                return true;
            }
            previous = cluster.chars().last().unwrap_or(previous);
        }
        false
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
                    display_width(line) <= columns || !has_permitted_break(line),
                    "line {line:?} is wider than {columns} with a permitted break"
                );
            }
        });
    }

    /// A whitespace-only wrapping algorithm, kept as an oracle
    /// for plain ASCII.
    fn split_whitespace_wrap(content: &str, columns: usize) -> Vec<String> {
        let mut lines = Vec::new();
        for paragraph in content.split('\n') {
            let mut words = paragraph.split_whitespace();
            let Some(first) = words.next() else {
                lines.push(String::new());
                continue;
            };
            let mut current = String::new();
            split_whitespace_place(&mut current, first, columns, &mut lines);
            for word in words {
                split_whitespace_place(&mut current, word, columns, &mut lines);
            }
            if !current.is_empty() {
                lines.push(current);
            }
        }
        lines
    }

    /// Places one word with whitespace-only breaking.
    fn split_whitespace_place(
        current: &mut String,
        word: &str,
        columns: usize,
        lines: &mut Vec<String>,
    ) {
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
        }
    }

    // A characterization test: plain ASCII matches whitespace-only wrapping.
    #[test]
    fn plain_ascii_wrapping_matches_whitespace_wrapping() {
        let alphabet = proptest::sample::select(alloc::vec!['a', 'B', 'z', '0', '9', ' ']);
        proptest::proptest!(|(characters in proptest::collection::vec(alphabet, 0..120),
                               columns in 1usize..=40)| {
            let text: String = characters.into_iter().collect();
            assert_eq!(
                wrap_paragraphs(&text, columns),
                split_whitespace_wrap(&text, columns),
                "{text:?} at {columns} columns"
            );
        });
    }
}
