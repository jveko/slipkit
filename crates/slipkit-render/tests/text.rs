//! Text drawing tests.
#![cfg(feature = "bundled-font")]

mod common;

use slipkit_core::layout::TextStyle;
use slipkit_core::profile::by_id;
use slipkit_core::protocol::Bitmap;
use slipkit_render::{Error, Painter, Point, Size, fill_rect};
use unicode_width::UnicodeWidthStr;

use crate::common::{art, style};

fn profile() -> slipkit_core::Profile {
    by_id("TM-T88V").unwrap()
}

/// The number of black dots in a bitmap.
fn ink(bitmap: &Bitmap) -> usize {
    (0..bitmap.height())
        .flat_map(|y| (0..bitmap.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| bitmap.get(x, y))
        .count()
}

#[test]
fn cell_text_draws_three_cells() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let mut bitmap = Bitmap::new(48, 24).unwrap();
    let size = painter.draw_cell_text(
        &mut bitmap,
        "Hi!",
        &style([1, 1]),
        &profile,
        Point { x: 0, y: 0 },
    );
    assert_eq!(
        size,
        Size {
            width: 36,
            height: 24
        }
    );
    insta::assert_snapshot!("cell_text_three_cells", art(&bitmap));
}

#[test]
fn cell_text_magnifies_both_axes() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let mut bitmap = Bitmap::new(48, 48).unwrap();
    let size = painter.draw_cell_text(
        &mut bitmap,
        "AB",
        &style([2, 2]),
        &profile,
        Point { x: 0, y: 0 },
    );
    assert_eq!(
        size,
        Size {
            width: 48,
            height: 48
        }
    );
    assert!(ink(&bitmap) > 0);
}

#[test]
fn whole_string_width_matches_measure() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);
    for text in ["A", "漢", "e\u{301}", "👨‍👩‍👧‍👦", "لا", "A\tB"] {
        let expected = Size {
            width: u32::try_from(UnicodeWidthStr::width(text)).unwrap() * 12,
            height: 24,
        };
        assert_eq!(
            painter.measure_cell_text(text, &style, &profile),
            expected,
            "measure {text:?}"
        );
        let mut bitmap = Bitmap::new(64, 24).unwrap();
        assert_eq!(
            painter.draw_cell_text(&mut bitmap, text, &style, &profile, Point { x: 0, y: 0 }),
            expected,
            "draw {text:?}"
        );
    }
    assert_eq!(UnicodeWidthStr::width("لا"), 1);
    assert_eq!(UnicodeWidthStr::width("A\tB"), 3);
}

#[test]
fn bold_adds_a_second_strike() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let normal = style([1, 1]);
    let bold = TextStyle {
        bold: true,
        ..normal
    };
    let mut plain = Bitmap::new(16, 24).unwrap();
    let mut struck = Bitmap::new(16, 24).unwrap();
    painter.draw_cell_text(&mut plain, "I", &normal, &profile, Point { x: 0, y: 0 });
    painter.draw_cell_text(&mut struck, "I", &bold, &profile, Point { x: 0, y: 0 });
    for y in 0..24 {
        for x in 0..16 {
            if plain.get(x, y) {
                assert!(struck.get(x, y), "bold cleared ({x}, {y})");
            }
        }
    }
    assert!(ink(&struck) > ink(&plain));
    let shifted = (0..15)
        .any(|x| (0..24).any(|y| plain.get(x, y) && struck.get(x + 1, y) && !plain.get(x + 1, y)));
    assert!(shifted, "no second strike one dot to the right");
}

#[test]
fn underline_is_one_dot_under_spaces() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = TextStyle {
        underline: true,
        ..style([1, 1])
    };
    let mut bitmap = Bitmap::new(40, 24).unwrap();
    painter.draw_cell_text(&mut bitmap, "A B", &style, &profile, Point { x: 0, y: 0 });
    let full: Vec<u16> = (0..24)
        .filter(|&y| (0..36).all(|x| bitmap.get(x, y)))
        .collect();
    assert_eq!(full.len(), 1, "underline is one row: {full:?}");
    let row = full[0];
    assert!(row >= 2);
    assert!(!(12..24).all(|x| bitmap.get(x, row - 1)));
    assert!(!(12..24).all(|x| bitmap.get(x, row + 1)));
    assert!((12..24).all(|x| bitmap.get(x, row)), "space is underlined");
    let glyph_bottom = (0..row)
        .filter(|&y| (0..12).any(|x| bitmap.get(x, y)))
        .max()
        .unwrap();
    assert!(glyph_bottom <= row - 2, "underline sits below the baseline");
}

#[test]
fn invert_fills_the_cell() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = TextStyle {
        invert: true,
        ..style([1, 1])
    };
    let mut bitmap = Bitmap::new(16, 24).unwrap();
    let size = painter.draw_cell_text(&mut bitmap, " ", &style, &profile, Point { x: 0, y: 0 });
    assert_eq!(
        size,
        Size {
            width: 12,
            height: 24
        }
    );
    for y in 0..24 {
        for x in 0..12 {
            assert!(bitmap.get(x, y), "cell dot ({x}, {y}) is white");
        }
        for x in 12..16 {
            assert!(!bitmap.get(x, y), "invert left the cell ({x}, {y})");
        }
    }
}

#[test]
fn negative_position_clips() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let mut bitmap = Bitmap::new(24, 24).unwrap();
    let size = painter.draw_cell_text(
        &mut bitmap,
        "Hi",
        &style([1, 1]),
        &profile,
        Point { x: -6, y: -6 },
    );
    assert_eq!(
        size,
        Size {
            width: 24,
            height: 24
        }
    );
    assert!(ink(&bitmap) > 0);
}

#[test]
fn missing_glyphs_are_reported() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);
    assert_eq!(painter.missing_glyphs("A漢", &style, &profile), vec!['漢']);
    assert!(painter.missing_glyphs("A", &style, &profile).is_empty());
    assert!(painter.missing_glyphs("\tA", &style, &profile).is_empty());
    assert!(
        painter
            .missing_glyphs("\u{7f}", &style, &profile)
            .is_empty()
    );
    assert!(
        painter
            .missing_glyphs("\u{85}", &style, &profile)
            .is_empty()
    );
}

#[test]
fn control_characters_take_their_width() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);
    for text in ["\t", "\u{7f}", "\u{85}"] {
        let mut bitmap = Bitmap::new(24, 24).unwrap();
        let size =
            painter.draw_cell_text(&mut bitmap, text, &style, &profile, Point { x: 0, y: 0 });
        assert_eq!(
            size,
            Size {
                width: 12,
                height: 24
            }
        );
        assert_eq!(ink(&bitmap), 0, "{text:?} drew ink");
    }
}

#[test]
fn a_cluster_cannot_spill_outside_its_box() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);

    let mut joined = Bitmap::new(24, 24).unwrap();
    let size = painter.draw_cell_text(&mut joined, "لا", &style, &profile, Point { x: 0, y: 0 });
    assert_eq!(
        size,
        Size {
            width: 12,
            height: 24
        }
    );
    for x in 12..24 {
        for y in 0..24 {
            assert!(!joined.get(x, y), "Lam-Alef spilled at ({x}, {y})");
        }
    }

    let mut mixed = Bitmap::new(64, 24).unwrap();
    let size = painter.draw_cell_text(&mut mixed, "A漢B", &style, &profile, Point { x: 0, y: 0 });
    assert_eq!(size.width, 48);
    let mut alone = Bitmap::new(64, 24).unwrap();
    painter.draw_cell_text(&mut alone, "B", &style, &profile, Point { x: 0, y: 0 });
    for x in 36..64 {
        for y in 0..24 {
            assert_eq!(
                mixed.get(x, y),
                alone.get(x - 36, y),
                "B moved at ({x}, {y})"
            );
        }
    }
}

#[test]
fn invert_leaves_the_glyph_white() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = TextStyle {
        invert: true,
        ..style([1, 1])
    };
    let mut bitmap = Bitmap::new(16, 24).unwrap();
    painter.draw_cell_text(&mut bitmap, "I", &style, &profile, Point { x: 0, y: 0 });
    let white = (0..24)
        .flat_map(|y| (0..12).map(move |x| (x, y)))
        .filter(|&(x, y)| !bitmap.get(x, y))
        .count();
    assert!(white > 0, "the glyph is not white inside the filled cell");
}

#[test]
fn fill_rect_clips() {
    let mut bitmap = Bitmap::new(16, 16).unwrap();
    fill_rect(
        &mut bitmap,
        Point { x: -4, y: -4 },
        Size {
            width: 12,
            height: 12,
        },
    );
    for y in 0..16 {
        for x in 0..16 {
            assert_eq!(bitmap.get(x, y), x < 8 && y < 8, "dot ({x}, {y})");
        }
    }
}

#[test]
fn system_fonts_draw_a_missing_symbol() {
    let profile = profile();
    let painter = Painter::with_system_fonts().unwrap();
    let style = style([1, 1]);
    if !painter.missing_glyphs("☃", &style, &profile).is_empty() {
        return;
    }
    let mut bitmap = Bitmap::new(24, 24).unwrap();
    painter.draw_cell_text(&mut bitmap, "☃", &style, &profile, Point { x: 0, y: 0 });
    assert!(ink(&bitmap) > 0, "a resolved snowman drew no ink");
}

#[test]
fn font_data_must_parse() {
    assert!(matches!(
        Painter::with_font_data(vec![0; 32]),
        Err(Error::Font(_))
    ));
}

#[test]
fn several_faces_register() {
    let bytes = include_bytes!("../fonts/IBMPlexMono-Regular.ttf").to_vec();
    let mut painter = Painter::with_font_data(bytes.clone()).unwrap();
    painter.add_font_data(bytes.clone()).unwrap();
    painter.add_font_data(bytes).unwrap();
}

#[test]
fn whitespace_clusters_are_blank() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);

    assert!(
        painter
            .missing_glyphs("\u{a0}", &style, &profile)
            .is_empty(),
        "U+00A0 must not be missing"
    );
    let mut bitmap = Bitmap::new(24, 24).unwrap();
    let size = painter.draw_cell_text(
        &mut bitmap,
        "\u{a0}",
        &style,
        &profile,
        Point { x: 0, y: 0 },
    );
    assert_eq!(size.width, 12);
    assert_eq!(ink(&bitmap), 0, "U+00A0 drew ink");

    assert_eq!(
        painter.missing_glyphs("\u{2028}", &style, &profile),
        vec!['\u{2028}']
    );
    let mut bitmap = Bitmap::new(24, 24).unwrap();
    let size = painter.draw_cell_text(
        &mut bitmap,
        "\u{2028}",
        &style,
        &profile,
        Point { x: 0, y: 0 },
    );
    assert_eq!(size.width, UnicodeWidthStr::width("\u{2028}") as u32 * 12);
    assert_eq!(ink(&bitmap), 0, "U+2028 drew ink");
}

#[test]
fn add_font_data_clears_the_caches() {
    let profile = profile();
    let bytes = include_bytes!("../fonts/IBMPlexMono-Regular.ttf").to_vec();
    let mut painter = Painter::with_font_data(bytes.clone()).unwrap();
    let style = style([1, 1]);
    let before = painter.missing_glyphs("A漢", &style, &profile);
    painter.add_font_data(bytes).unwrap();
    assert_eq!(painter.missing_glyphs("A漢", &style, &profile), before);
    assert_eq!(before, vec!['漢']);
}

#[test]
fn painter_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Painter>();
}
