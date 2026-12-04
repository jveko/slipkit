#![allow(dead_code)]

use slipkit_core::layout::TextStyle;
use slipkit_core::protocol::Bitmap;

/// Renders a bitmap as text, one line per row, with `#` for black dots.
pub fn art(bitmap: &Bitmap) -> String {
    (0..bitmap.height())
        .map(|y| {
            (0..bitmap.width())
                .map(|x| if bitmap.get(x, y) { '#' } else { '.' })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A text style with the given magnification and default settings.
pub fn style(size: [u8; 2]) -> TextStyle {
    TextStyle {
        size,
        ..TextStyle::default()
    }
}
