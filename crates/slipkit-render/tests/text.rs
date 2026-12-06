//! Text drawing tests.
#![cfg(feature = "bundled-font")]

mod common;

use slipkit_core::layout::{TextStyle, display_width};
use slipkit_core::profile::by_id;
use slipkit_core::protocol::Bitmap;
use slipkit_render::{Error, Painter, Point, Rect, Size, TextOptions, fill_rect};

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

/// A mask unioned with a copy struck one dot to the right inside its box.
fn struck_mask(bitmap: &Bitmap, box_width: u16) -> Bitmap {
    let mut out = Bitmap::new(bitmap.width(), bitmap.height()).unwrap();
    for y in 0..bitmap.height() {
        for x in 0..box_width {
            if !bitmap.get(x, y) {
                continue;
            }
            out.set(x, y, true);
            if x + 1 < box_width {
                out.set(x + 1, y, true);
            }
        }
    }
    out
}

fn cjk_data() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/mplus1code-cjk-subset.otf"
    ))
    .expect("the CJK fixture exists")
}

/// A painter with the checked-in CJK subset as a Han and kana fallback.
fn cjk() -> Painter {
    Painter::with_font_data(cjk_data()).unwrap()
}

fn naskh_data() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/noto-naskh-arabic-subset.ttf"
    ))
    .expect("the Naskh fixture exists")
}

/// A painter with the checked-in Naskh subset as an Arabic fallback.
fn naskh() -> Painter {
    Painter::with_font_data(naskh_data()).unwrap()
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
fn shaped_text_draws_latin() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);
    let mut bitmap = Bitmap::new(64, 24).unwrap();
    let size = painter.draw_shaped_text(
        &mut bitmap,
        "Kopi",
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions::default(),
    );
    assert_eq!(
        size.width,
        painter.measure_shaped_text("Kopi", &style, &profile).width
    );
    assert!(ink(&bitmap) > 0, "shaped text drew no ink");
    insta::assert_snapshot!("shaped_text_latin", art(&bitmap));
}

#[test]
fn shaped_text_counts_lines() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);
    let mut bitmap = Bitmap::new(64, 48).unwrap();
    let size = painter.draw_shaped_text(
        &mut bitmap,
        "A\nB",
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions::default(),
    );
    assert_eq!(size.height, 48);
    assert_eq!(
        size.width,
        painter.measure_shaped_text("A\nB", &style, &profile).width
    );
    let has_ink = |rows: std::ops::Range<u16>| {
        rows.into_iter()
            .any(|y| (0..bitmap.width()).any(|x| bitmap.get(x, y)))
    };
    assert!(has_ink(0..24), "the first line must draw ink");
    assert!(has_ink(24..48), "the second line must draw ink");
}

#[test]
fn shaped_text_lines_step_by_the_requested_line_box() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let inverted = TextStyle {
        invert: true,
        ..style([1, 1])
    };
    let mut bitmap = Bitmap::new(32, 90).unwrap();
    let size = painter.draw_shaped_text(
        &mut bitmap,
        "A\nA",
        &inverted,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions {
            line_height: Some(34),
            ..TextOptions::default()
        },
    );
    assert_eq!(size.height, 68);
    let width = u16::try_from(size.width).unwrap();

    // The inverted fill inks the background black and the glyphs white, so the
    // first white row in each band is where that line's glyphs start.
    let first_white_row =
        |top: u16, bottom: u16| (top..bottom).find(|&y| (0..width).any(|x| !bitmap.get(x, y)));
    let first = first_white_row(0, 34).expect("the first line draws glyphs");
    let second = first_white_row(34, 68).expect("the second line draws glyphs");
    assert_eq!(second - first, 34, "the lines step by the requested box");

    for y in 0..68 {
        assert!(
            (0..width).any(|x| bitmap.get(x, y)),
            "the inverted fill covers row {y}"
        );
    }
    assert!(
        !(0..width).any(|x| bitmap.get(x, 68)),
        "the inverted fill stops at the returned height"
    );
}

#[test]
fn shaped_text_clips_to_the_box() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);
    let mut bitmap = Bitmap::new(64, 24).unwrap();
    let size = painter.draw_shaped_text(
        &mut bitmap,
        "Kopi",
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions {
            clip: Some(Rect {
                x: 0,
                y: 0,
                width: 20,
                height: 24,
            }),
            line_height: None,
        },
    );
    assert_eq!(size, painter.measure_shaped_text("Kopi", &style, &profile));
    assert!(size.width > 20, "the measured width must be unclipped");
    assert!(ink(&bitmap) > 0, "clipped shaped text drew no ink");
    for y in 0..24 {
        for x in 0..64 {
            if bitmap.get(x, y) {
                assert!(x < 20, "dot ({x}, {y}) is outside the clip");
            }
        }
    }
}

#[test]
fn shaped_text_shares_the_cell_baseline() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let style = style([1, 1]);
    let mut cell = Bitmap::new(24, 24).unwrap();
    let mut shaped = Bitmap::new(24, 24).unwrap();
    painter.draw_cell_text(&mut cell, "A", &style, &profile, Point { x: 0, y: 0 });
    painter.draw_shaped_text(
        &mut shaped,
        "A",
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions::default(),
    );
    let rows = |bitmap: &Bitmap| {
        (0..bitmap.height())
            .filter(|&y| (0..bitmap.width()).any(|x| bitmap.get(x, y)))
            .collect::<Vec<_>>()
    };
    assert_eq!(rows(&shaped), rows(&cell));
}

#[test]
fn shaped_text_keeps_the_primary_baseline_with_fallback() {
    let profile = profile();
    let style = style([1, 1]);
    assert_eq!(
        Painter::new()
            .unwrap()
            .missing_glyphs("漢", &style, &profile),
        vec!['漢'],
        "the bundled face must lack the fallback glyph"
    );
    let painter = cjk();
    assert!(
        painter.missing_glyphs("漢", &style, &profile).is_empty(),
        "the CJK subset must resolve the fallback glyph"
    );
    let a_width = painter.measure_shaped_text("A", &style, &profile).width;
    let rows_in = |bitmap: &Bitmap, width: u32| {
        (0..bitmap.height())
            .filter(|&y| (0..width).any(|x| bitmap.get(x as u16, y)))
            .collect::<Vec<_>>()
    };
    let mut a = Bitmap::new(64, 24).unwrap();
    let mut a_han = Bitmap::new(64, 24).unwrap();
    painter.draw_shaped_text(
        &mut a,
        "A",
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions::default(),
    );
    painter.draw_shaped_text(
        &mut a_han,
        "A漢",
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions::default(),
    );
    assert_eq!(rows_in(&a, a_width), rows_in(&a_han, a_width));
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
            width: u32::try_from(display_width(text)).unwrap() * 12,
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
    assert_eq!(display_width("لا"), 1);
    assert_eq!(display_width("A\tB"), 3);
}

#[test]
fn bold_and_regular_masks_differ() {
    let profile = profile();
    let painter = Painter::new().unwrap();
    let normal = style([1, 1]);
    let bold = TextStyle {
        bold: true,
        ..normal
    };
    let mut plain = Bitmap::new(24, 24).unwrap();
    let mut heavy = Bitmap::new(24, 24).unwrap();
    painter.draw_cell_text(&mut plain, "H", &normal, &profile, Point { x: 0, y: 0 });
    painter.draw_cell_text(&mut heavy, "H", &bold, &profile, Point { x: 0, y: 0 });
    assert!(ink(&heavy) > ink(&plain), "the bold face inks more");
    assert_ne!(
        heavy,
        struck_mask(&plain, 12),
        "a bold face is not a one-dot strike"
    );
}

#[test]
fn bold_adds_a_second_strike() {
    let profile = profile();
    let painter = naskh();
    let normal = style([1, 1]);
    let bold = TextStyle {
        bold: true,
        ..normal
    };
    let mut plain = Bitmap::new(24, 24).unwrap();
    let mut struck = Bitmap::new(24, 24).unwrap();
    painter.draw_cell_text(&mut plain, "م", &normal, &profile, Point { x: 0, y: 0 });
    painter.draw_cell_text(&mut struck, "م", &bold, &profile, Point { x: 0, y: 0 });
    assert!(ink(&plain) > 0, "the fallback glyph drew no ink");
    assert_eq!(
        struck,
        struck_mask(&plain, 12),
        "the fallback strike is the mask plus one dot"
    );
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
fn fallback_face_draws_a_glyph_the_primary_lacks() {
    let profile = profile();
    let style = style([1, 1]);
    assert_eq!(
        Painter::new()
            .unwrap()
            .missing_glyphs("漢", &style, &profile),
        vec!['漢'],
        "the bundled face must lack 漢"
    );
    let painter = cjk();
    assert!(
        painter.missing_glyphs("漢", &style, &profile).is_empty(),
        "the CJK subset must resolve 漢"
    );
    let mut bitmap = Bitmap::new(24, 24).unwrap();
    painter.draw_cell_text(&mut bitmap, "漢", &style, &profile, Point { x: 0, y: 0 });
    assert!(ink(&bitmap) > 0, "a resolved fallback glyph drew no ink");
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
    let bytes = include_bytes!("../fonts/IBMPlexMono-Medium.ttf").to_vec();
    let mut painter = Painter::with_font_data(bytes.clone()).unwrap();
    painter.add_font_data(bytes.clone()).unwrap();
    painter.add_font_data(bytes).unwrap();
}

#[test]
fn a_same_family_face_replaces_the_bundled_weight() {
    let profile = profile();
    let style = style([1, 1]);
    let bundled = Painter::new().unwrap();
    let regular =
        Painter::with_font_data(include_bytes!("../testdata/IBMPlexMono-Regular.ttf").to_vec())
            .unwrap();
    let mut one = Bitmap::new(24, 24).unwrap();
    let mut two = Bitmap::new(24, 24).unwrap();
    bundled.draw_cell_text(&mut one, "H", &style, &profile, Point { x: 0, y: 0 });
    regular.draw_cell_text(&mut two, "H", &style, &profile, Point { x: 0, y: 0 });
    assert_ne!(
        one.data(),
        two.data(),
        "a same-family face passed to with_font_data replaces the bundled weight"
    );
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
    assert_eq!(size.width, display_width("\u{2028}") as u32 * 12);
    assert_eq!(ink(&bitmap), 0, "U+2028 drew ink");
}

#[test]
fn add_font_data_clears_the_caches() {
    let profile = profile();
    let bytes = include_bytes!("../fonts/IBMPlexMono-Medium.ttf").to_vec();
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
