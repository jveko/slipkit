//! Geometry types and rectangle filling.
//!
//! Every value is in printer dots. The origin is the top-left corner of the
//! target bitmap, and `x` grows to the right and `y` grows down.

use slipkit_core::protocol::Bitmap;

/// A position in target dots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Point {
    /// Horizontal offset in dots. Negative values draw partly outside the target.
    pub x: i32,
    /// Vertical offset in dots. Negative values draw partly outside the target.
    pub y: i32,
}

/// A size in dots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Size {
    /// Width in dots.
    pub width: u32,
    /// Height in dots.
    pub height: u32,
}

/// An axis-aligned rectangle in target dots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    /// Left edge in dots. May be negative.
    pub x: i32,
    /// Top edge in dots. May be negative.
    pub y: i32,
    /// Width in dots.
    pub width: u32,
    /// Height in dots.
    pub height: u32,
}

/// Ink of one shaped line around its origin, in dots.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShapedInk {
    /// Ink above the baseline in dots.
    pub above: u16,
    /// Ink below the baseline in dots.
    pub below: u16,
    /// Ink left of the line origin in dots.
    ///
    /// A glyph whose mask reaches past the start of the line, for example
    /// through a negative side bearing, counts here. Inverted text fills its
    /// box and has no ink outside it, so both horizontal extents are zero.
    pub left: u16,
    /// Ink past the last advance dot on the right, in dots.
    ///
    /// The line advance covers the columns `0..advance`; ink that reaches the
    /// column after it counts here. The doubled strike of a fallback face that
    /// cannot reach the bold weight counts when it is the right-most black dot.
    /// A face that draws the bold weight itself counts only its own ink.
    pub right: u16,
}

/// Options for shaped text drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextOptions {
    /// Clip every drawn dot to this rectangle, in target dots.
    pub clip: Option<Rect>,
    /// Line box height in dots. `None` uses the profile cell height times the
    /// vertical magnification (`size[1]`). `Some` uses the box as given, so it
    /// is already magnified.
    pub line_height: Option<u16>,
}

/// Fills a rectangle with black dots.
///
/// The rectangle is clipped to the target bitmap. Negative positions and sizes
/// that reach past the right or bottom edge simply draw the visible part.
///
/// # Examples
///
/// ```
/// use slipkit_core::protocol::Bitmap;
/// use slipkit_render::{Point, Size, fill_rect};
///
/// let mut bitmap = Bitmap::new(16, 16).unwrap();
/// fill_rect(&mut bitmap, Point { x: 2, y: 2 }, Size { width: 4, height: 4 });
/// assert!(bitmap.get(2, 2));
/// assert!(!bitmap.get(6, 6));
/// ```
pub fn fill_rect(target: &mut Bitmap, at: Point, size: Size) {
    let x0 = i64::from(at.x).max(0);
    let y0 = i64::from(at.y).max(0);
    let x1 = i64::from(at.x)
        .saturating_add(i64::from(size.width))
        .min(i64::from(target.width()));
    let y1 = i64::from(at.y)
        .saturating_add(i64::from(size.height))
        .min(i64::from(target.height()));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            target.set(x as u16, y as u16, true);
        }
    }
}
