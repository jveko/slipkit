//! Unicode line breaking and space collapsing for text leaves.
//!
//! The rules come from UAX #14, the Unicode line-breaking algorithm, and
//! UAX #29, which defines grapheme clusters. This module is the only place that
//! names the two table crates, so a replacement changes only this file.

use alloc::borrow::Cow;
use alloc::string::String;

use unicode_linebreak::{BreakClass, break_property, linebreaks};
use unicode_segmentation::UnicodeSegmentation;

/// One piece of a paragraph between two line-break opportunities.
///
/// The piece is a slice of the paragraph. It has no collapsible whitespace at
/// either end. A leading run of collapsible whitespace is dropped, and an
/// internal run is reported by [`LineChunk::space_before`] on the piece that
/// follows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct LineChunk<'a> {
    /// The piece text, without collapsible whitespace at either end.
    pub text: &'a str,
    /// True when a collapsible separator preceded this piece, so a line that
    /// keeps it with the previous piece needs one space between them.
    pub space_before: bool,
}

/// Splits a paragraph at the positions where a line may break.
///
/// The pieces are slices of `paragraph`. This does not collapse whitespace;
/// wrap callers pass text that [`collapse_spaces`] has normalized.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::line_chunks;
///
/// let pieces: Vec<_> = line_chunks("Rp\u{A0}12.500").collect();
/// assert_eq!(pieces.len(), 1);
/// assert_eq!(pieces[0].text, "Rp\u{A0}12.500");
///
/// let pieces: Vec<_> = line_chunks("a-b").collect();
/// assert_eq!(pieces[0].text, "a-");
/// assert_eq!(pieces[1].text, "b");
/// ```
pub fn line_chunks(paragraph: &str) -> impl Iterator<Item = LineChunk<'_>> + '_ {
    let mut breaks = linebreaks(paragraph);
    let mut start = 0;
    let mut pending = false;
    let mut emitted = false;
    core::iter::from_fn(move || {
        loop {
            let (end, _) = breaks.next()?;
            let piece = &paragraph[start..end];
            start = end;
            let text = piece.trim_matches(is_collapsible);
            if text.is_empty() {
                if !piece.is_empty() && emitted {
                    pending = true;
                }
                continue;
            }
            let lead = text.as_ptr() as usize - piece.as_ptr() as usize;
            let space_before = pending || (lead > 0 && emitted);
            pending = piece.len() > lead + text.len();
            emitted = true;
            return Some(LineChunk { text, space_before });
        }
    })
}

/// Collapses collapsible whitespace in a paragraph to single spaces.
///
/// Every run of space, `\t`, `\n`, `\r`, `\x0B`, `\x0C`, NEL U+0085, line
/// separator U+2028 or paragraph separator U+2029 becomes one space, and
/// leading and trailing runs are dropped. This is independent of where a line
/// may break. Other spaces are content: U+00A0, U+1680, U+2000 to U+200A,
/// U+202F, U+205F and U+3000 stay as they are. Returns the input borrowed
/// when there is nothing to collapse.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::collapse_spaces;
///
/// assert_eq!(&*collapse_spaces("Total    : 5"), "Total : 5");
/// assert_eq!(&*collapse_spaces("Rp\u{A0}12.500"), "Rp\u{A0}12.500");
/// ```
pub fn collapse_spaces(text: &str) -> Cow<'_, str> {
    if !text.chars().any(is_collapsible) {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut pending = false;
    for character in text.chars() {
        if is_collapsible(character) {
            pending = true;
            continue;
        }
        if pending && !out.is_empty() {
            out.push(' ');
        }
        pending = false;
        out.push(character);
    }
    Cow::Owned(out)
}

/// Whether a line break between `previous` and `next` is refused.
///
/// A refused boundary is one that UAX #14 keeps together. The check is
/// deliberately conservative: a no-break space keeps the text on both sides in
/// one run, and a space never starts a line.
pub(super) fn joins(previous: char, next: char) -> bool {
    use BreakClass::{
        CombiningMark, NonBreakingGlue, Space, WordJoiner, ZeroWidthJoiner, ZeroWidthSpace,
    };

    matches!(
        break_property(previous as u32),
        NonBreakingGlue | WordJoiner | ZeroWidthJoiner
    ) || matches!(
        break_property(next as u32),
        NonBreakingGlue | WordJoiner | ZeroWidthSpace | ZeroWidthJoiner | CombiningMark | Space
    )
}

/// Returns the grapheme clusters of `text`.
pub(super) fn graphemes(text: &str) -> impl Iterator<Item = &str> + '_ {
    text.graphemes(true)
}

/// Returns `text` without collapsible whitespace at its end.
pub(super) fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_collapsible)
}

/// Whether `character` is collapsible whitespace.
///
/// This is the set [`collapse_spaces`] removes. It is stated explicitly because
/// `char::is_ascii_whitespace` excludes the vertical tab.
fn is_collapsible(character: char) -> bool {
    matches!(
        character,
        ' ' | '\t' | '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

#[cfg(test)]
mod tests {
    use alloc::borrow::Cow;
    use alloc::vec::Vec;

    use super::*;

    #[test]
    fn no_break_spaces_stay_in_one_piece() {
        let pieces: Vec<_> = line_chunks("Rp\u{A0}12.500").collect();
        assert_eq!(pieces.len(), 1);
        assert_eq!(pieces[0].text, "Rp\u{A0}12.500");
        assert!(!pieces[0].space_before);
        assert_eq!(line_chunks("a\u{2007}b").count(), 1);
        assert_eq!(line_chunks("a\u{202F}b").count(), 1);
    }

    #[test]
    fn the_other_pieces_and_collapse_cases() {
        let pieces: Vec<_> = line_chunks("a\u{3000}b").collect();
        assert_eq!(pieces[0].text, "a\u{3000}");
        assert!(!pieces[0].space_before);
        assert_eq!(pieces[1].text, "b");
        assert_eq!(line_chunks("a\u{200B}b").next().unwrap().text, "a\u{200B}");
        assert_eq!(line_chunks("a\u{00AD}b").next().unwrap().text, "a\u{00AD}");
        assert_eq!(line_chunks("a\u{2060}b").count(), 1);
        assert_eq!(line_chunks("a\u{200D}b").count(), 1);
        assert_eq!(line_chunks("日本語").count(), 3);
        assert_eq!(line_chunks("a-b").next().unwrap().text, "a-");
        assert_eq!(line_chunks("[ foo ]").count(), 1);
        assert_eq!(line_chunks("foo !").count(), 1);
        let spaces: Vec<_> = line_chunks("a  b").collect();
        assert_eq!((spaces[1].text, spaces[1].space_before), ("b", true));
        for text in ["a\tb", "a\rb", "a\u{0B}b", "a\u{0C}b", "a\u{2028}b"] {
            assert_eq!(line_chunks(text).count(), 2, "{text:?}");
        }
        let pieces: Vec<_> = line_chunks("a\u{2000}b").collect();
        assert_eq!(pieces[0].text, "a\u{2000}");
        let leading: Vec<_> = line_chunks("  a").collect();
        assert_eq!((leading[0].text, leading[0].space_before), ("a", false));
        let glued: Vec<_> = line_chunks("  :").collect();
        assert_eq!((glued[0].text, glued[0].space_before), (":", false));
        assert_eq!(&*collapse_spaces("Total    : 5"), "Total : 5");
        assert_eq!(&*collapse_spaces("a  b"), "a b");
        assert_eq!(&*collapse_spaces("a  bc"), "a bc");
        assert_eq!(&*collapse_spaces("  a"), "a");
        for text in ["a\u{A0}b", "a\u{3000}b", "a\u{2000}b"] {
            assert_eq!(&*collapse_spaces(text), text);
        }
        for text in [
            "a\nb",
            "a\tb",
            "a\rb",
            "a\u{0B}b",
            "a\u{0C}b",
            "a\u{85}b",
            "a\u{2028}b",
            "a\u{2029}b",
        ] {
            assert_eq!(&*collapse_spaces(text), "a b", "{text:?}");
        }
        assert!(matches!(collapse_spaces("abc"), Cow::Borrowed(_)));
    }
}
