//! Shaped measurement, vertical reserve and ink tests.
#![cfg(feature = "bundled-font")]

use slipkit_core::layout::{TextFit, TextMeasure, TextStyle, display_width};
use slipkit_core::model::Font;
use slipkit_core::profile::{CodePageSlot, PrinterFont, Profile, by_id};
use slipkit_core::protocol::Bitmap;
use slipkit_render::{Painter, Point, ShapedInk, TextOptions};

const ARABIC: &str = "مرحبا بالعالم";
const HARAKAT: &str = "مَرْحَبًا";
const IN_WORD: &str = "في";
const BASMALA: &str = "بِسْمِ اللَّهِ";
const MOUNTAINS: &str = "جِبَال";
const FATHA: &str = "\u{64E}";

fn profile() -> Profile {
    by_id("TM-T88V").unwrap()
}

/// A painter with the checked-in Naskh subset as an Arabic fallback.
fn naskh() -> Painter {
    let data = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/noto-naskh-arabic-subset.ttf"
    ))
    .expect("the Naskh fixture exists");
    Painter::with_font_data(data).unwrap()
}

fn style(font: Font) -> TextStyle {
    TextStyle {
        font,
        overflow: None,
        ..TextStyle::default()
    }
}

/// The number of black dots in a bitmap.
fn ink(bitmap: &Bitmap) -> usize {
    (0..bitmap.height())
        .flat_map(|y| (0..bitmap.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| bitmap.get(x, y))
        .count()
}

#[test]
fn shaped_text_wraps_at_spaces_and_reserves_the_line_box() {
    let painter = naskh();
    let profile = profile();
    let style = style(Font::A);

    let wrapped = painter.measure_shaped(ARABIC, &style, &profile, TextFit::Width(60));
    assert_eq!(wrapped.lines, ["مرحبا", "بالعالم"]);
    assert_eq!(wrapped.width, 43);
    assert_eq!(wrapped.line_height, 26);
    for line in &wrapped.lines {
        let width = painter
            .measure_shaped(line, &style, &profile, TextFit::MaxContent)
            .width;
        assert!(
            width <= 60 || !line.contains(' '),
            "{line:?} is {width} dots and cannot break"
        );
    }

    let joined = painter.measure_shaped(ARABIC, &style, &profile, TextFit::Width(96));
    assert_eq!(joined.lines, [ARABIC]);
    assert_eq!(joined.width, 96);

    let split = painter.measure_shaped(ARABIC, &style, &profile, TextFit::Width(95));
    assert_eq!(split.lines, ["مرحبا", "بالعالم"]);

    let narrow = painter.measure_shaped(ARABIC, &style, &profile, TextFit::Width(30));
    assert_eq!(narrow.lines, ["مرحبا", "بالعالم"]);
    assert_eq!(narrow.width, 43);
}

#[test]
fn shaped_text_breaks_at_hyphens_like_the_cell_measure() {
    let painter = naskh();
    let profile = profile();
    let style = style(Font::A);
    let limit = painter
        .measure_shaped("abc-", &style, &profile, TextFit::MaxContent)
        .width;
    let wrapped = painter.measure_shaped("abc-def-ghi", &style, &profile, TextFit::Width(limit));
    assert_eq!(wrapped.lines, ["abc-", "def-", "ghi"]);
}

#[test]
fn a_smaller_cell_reserves_eighteen_dots() {
    let painter = naskh();
    let profile = profile();
    let measured = painter.measure_shaped(ARABIC, &style(Font::B), &profile, TextFit::MaxContent);
    assert_eq!(measured.line_height, 18);
    assert_eq!(measured.width, 58);
}

#[test]
fn fits_return_the_expected_lines() {
    let painter = naskh();
    let profile = profile();
    let style = style(Font::A);

    let min = painter.measure_shaped(ARABIC, &style, &profile, TextFit::MinContent);
    assert_eq!(min.lines, ["بالعالم"]);
    assert_eq!(min.width, 43);

    let max = painter.measure_shaped(ARABIC, &style, &profile, TextFit::MaxContent);
    assert_eq!(max.lines, [ARABIC]);
    assert_eq!(max.width, 96);

    let definite = painter.measure_shaped(ARABIC, &style, &profile, TextFit::Width(80));
    assert_eq!(definite.lines, ["مرحبا", "بالعالم"]);
    assert_eq!(definite.width, 43);
}

#[test]
fn wrap_off_returns_the_paragraphs_for_every_fit() {
    let painter = naskh();
    let profile = profile();
    let style = TextStyle {
        wrap: false,
        overflow: None,
        ..style(Font::A)
    };
    let text = "مرحبا\nبالعالم x";
    let paragraphs = ["مرحبا", "بالعالم x"];
    for fit in [
        TextFit::MinContent,
        TextFit::MaxContent,
        TextFit::Width(1),
        TextFit::Width(200),
    ] {
        let measured = painter.measure_shaped(text, &style, &profile, fit);
        assert_eq!(measured.lines, paragraphs, "fit {fit:?}");
        assert_eq!(measured.line_height, 26, "fit {fit:?}");
    }
}

#[test]
fn magnification_scales_the_width_and_the_box() {
    let painter = naskh();
    let profile = profile();
    let big = TextStyle {
        size: [2, 2],
        overflow: None,
        ..style(Font::A)
    };
    let measured = painter.measure_shaped(ARABIC, &big, &profile, TextFit::MaxContent);
    assert_eq!(measured.width, 192);
    assert_eq!(measured.line_height, 52);

    let small = TextStyle {
        size: [2, 2],
        overflow: None,
        ..style(Font::B)
    };
    let measured = painter.measure_shaped(ARABIC, &small, &profile, TextFit::MaxContent);
    assert_eq!(measured.width, 115);
    assert_eq!(measured.line_height, 36);
}

#[test]
fn equal_media_profiles_measure_equal() {
    let painter = naskh();
    let mut bare = profile();
    bare.id = String::from("bare");
    bare.name = String::from("bare");
    bare.fonts.clear();
    bare.code_pages.clear();

    let mut decorated = profile();
    decorated.id = String::from("decorated");
    decorated.name = String::from("decorated");
    decorated.fonts = vec![
        PrinterFont {
            index: 0,
            name: String::from("Font A"),
            columns: 40,
            cell_width: None,
            cell_height: None,
        },
        PrinterFont {
            index: 1,
            name: String::from("Font B"),
            columns: 56,
            cell_width: None,
            cell_height: None,
        },
    ];
    decorated.code_pages = vec![CodePageSlot {
        slot: 0,
        name: String::from("CP437"),
    }];

    for font in [Font::A, Font::B] {
        for text in [ARABIC, HARAKAT] {
            for fit in [TextFit::MinContent, TextFit::MaxContent, TextFit::Width(60)] {
                assert_eq!(
                    painter.measure_shaped(text, &style(font), &bare, fit),
                    painter.measure_shaped(text, &style(font), &decorated, fit),
                    "{text:?} font {font:?} fit {fit:?}"
                );
            }
        }
    }
}

#[test]
fn shaped_baseline_is_the_cell_baseline() {
    let painter = naskh();
    let t88 = profile();
    let t20 = by_id("TM-T20III").unwrap();

    assert_eq!(painter.shaped_baseline(&style(Font::A), &t88, 26), 20);
    assert_eq!(painter.shaped_baseline(&style(Font::B), &t88, 18), 13);
    assert_eq!(
        painter.shaped_baseline(&style(Font::A), &t88, 10),
        10,
        "a short box keeps the baseline inside it"
    );

    for font in [Font::A, Font::B] {
        let style = style(font);
        let cell = if font == Font::A { 20 } else { 13 };
        assert_eq!(
            painter.shaped_baseline(&style, &t20, 34),
            cell,
            "font {font:?} in the 203 dpi stride"
        );
        assert_eq!(
            painter.shaped_baseline(&style, &t88, 30),
            cell,
            "font {font:?} in the 180 dpi stride"
        );
    }
}

#[test]
fn ink_and_baseline_stay_inside_the_stride_box() {
    let painter = naskh();
    let t88 = profile();
    let t20 = by_id("TM-T20III").unwrap();
    let tsp = by_id("TSP100IV").unwrap();
    for (profile, stride) in [(&t20, 34u16), (&t88, 30), (&tsp, 32)] {
        for font in [Font::A, Font::B] {
            let style = style(font);
            let baseline = painter.shaped_baseline(&style, profile, stride);
            for text in [ARABIC, HARAKAT, IN_WORD, BASMALA, MOUNTAINS] {
                let ink = painter
                    .shaped_ink(text, &style, profile)
                    .expect("the fixture rasterizes every glyph");
                assert!(
                    ink.above <= baseline,
                    "{text:?} font {font:?}: {} dots of ink above a {baseline} dot baseline",
                    ink.above
                );
                assert!(
                    ink.below <= stride - baseline,
                    "{text:?} font {font:?}: {} dots of ink below the baseline in a {stride} dot box",
                    ink.below
                );
            }
        }
    }
    for (font, baseline) in [(Font::A, 20), (Font::B, 17)] {
        assert_eq!(
            painter.shaped_baseline(&style(font), &tsp, 32),
            baseline,
            "TSP100IV font {font:?} cell baseline"
        );
    }
}

#[test]
fn ink_pins_match_the_full_font() {
    let painter = naskh();
    let profile = profile();
    let pins = [
        (Font::A, HARAKAT, 15, 5),
        (Font::B, HARAKAT, 10, 3),
        (Font::A, IN_WORD, 14, 10),
        (Font::B, IN_WORD, 9, 6),
        (Font::A, BASMALA, 20, 8),
        (Font::B, BASMALA, 12, 5),
        (Font::A, MOUNTAINS, 14, 7),
        (Font::B, MOUNTAINS, 9, 5),
    ];
    for (font, text, above, below) in pins {
        assert_eq!(
            painter
                .shaped_ink(text, &style(font), &profile)
                .expect("the fixture rasterizes every glyph"),
            ShapedInk {
                above,
                below,
                ..ShapedInk::default()
            },
            "{text:?} font {font:?}"
        );
    }
}

#[test]
fn bold_hash_has_no_ink_past_its_advance() {
    let painter = Painter::new().unwrap();
    let profile = profile();
    let bold = TextStyle {
        bold: true,
        overflow: None,
        ..TextStyle::default()
    };
    // The bundled bold face widens `#` inside its advance instead of a strike.
    let ink = painter.shaped_ink("#", &bold, &profile).unwrap();
    assert_eq!(ink.right, 0, "the bold face must not overhang its advance");
    let plain = painter
        .shaped_ink("#", &TextStyle::default(), &profile)
        .unwrap();
    assert_eq!(plain.right, 0);
    assert_eq!(plain.left, 0);
}

#[test]
fn bold_fatha_has_one_more_right_dot_than_regular() {
    let painter = naskh();
    let profile = profile();
    for font in [Font::A, Font::B] {
        let bold = TextStyle {
            bold: true,
            overflow: None,
            ..style(font)
        };
        let plain = painter.shaped_ink(FATHA, &style(font), &profile).unwrap();
        let struck = painter.shaped_ink(FATHA, &bold, &profile).unwrap();
        assert!(
            struck.right > plain.right,
            "font {font:?}: the fallback strike must add a right dot"
        );
        assert_eq!(
            struck.right,
            plain.right + 1,
            "font {font:?}: the strike is one dot"
        );
    }
    let plain = painter
        .shaped_ink(FATHA, &style(Font::A), &profile)
        .unwrap();
    assert!(plain.right > 0, "the fatha overhangs its advance");
    let bold = painter
        .shaped_ink(
            FATHA,
            &TextStyle {
                bold: true,
                overflow: None,
                ..style(Font::A)
            },
            &profile,
        )
        .unwrap();
    assert_eq!(bold.right, plain.right + 1, "Font A");
}

#[test]
fn a_space_adds_no_sideways_ink() {
    let painter = Painter::new().unwrap();
    let profile = profile();
    let ink = painter
        .shaped_ink(" ", &TextStyle::default(), &profile)
        .unwrap();
    assert_eq!((ink.left, ink.right), (0, 0));
}

#[test]
fn ink_counts_above_and_below_the_baseline_separately() {
    let painter = naskh();
    let profile = profile();
    let style = style(Font::A);
    let full = painter.shaped_ink(ARABIC, &style, &profile).unwrap();
    let word = painter.shaped_ink("مرحبا", &style, &profile).unwrap();
    let marks = painter.shaped_ink(HARAKAT, &style, &profile).unwrap();
    assert_eq!(
        full,
        ShapedInk {
            above: 14,
            below: 7,
            ..ShapedInk::default()
        }
    );
    assert_eq!(
        word,
        ShapedInk {
            above: 14,
            below: 5,
            ..ShapedInk::default()
        }
    );
    assert_eq!(
        marks,
        ShapedInk {
            above: 15,
            below: 5,
            ..ShapedInk::default()
        }
    );
    assert!(
        marks.above > word.above,
        "the harakat must raise the top of the ink"
    );
    assert_eq!(
        marks.below, word.below,
        "the harakat must not change the bottom of the ink"
    );
}

#[test]
fn the_draw_uses_the_cell_baseline() {
    let painter = naskh();
    let profile = profile();
    let style = style(Font::A);
    let tall = painter.shaped_baseline(&style, &profile, 26);
    let cell = painter.shaped_baseline(&style, &profile, 24);
    assert_eq!(tall, cell, "the line box does not move the shaped baseline");
    assert_eq!(cell, 20, "the shaped baseline is the cell baseline");

    let mut cell_bitmap = Bitmap::new(200, 60).unwrap();
    painter.draw_shaped_text(
        &mut cell_bitmap,
        ARABIC,
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions::default(),
    );
    let mut tall_bitmap = Bitmap::new(200, 60).unwrap();
    painter.draw_shaped_text(
        &mut tall_bitmap,
        ARABIC,
        &style,
        &profile,
        Point { x: 0, y: 0 },
        TextOptions {
            line_height: Some(26),
            ..TextOptions::default()
        },
    );
    assert!(ink(&cell_bitmap) > 0, "the shaped draw must leave ink");
    assert!(ink(&tall_bitmap) > 0, "the shaped draw must leave ink");
    let rows = |bitmap: &Bitmap| -> Vec<u16> {
        (0..bitmap.height())
            .filter(|&y| (0..bitmap.width()).any(|x| bitmap.get(x, y)))
            .collect()
    };
    let cell_rows = rows(&cell_bitmap);
    let tall_rows = rows(&tall_bitmap);
    let cell_top = i64::from(*cell_rows.first().unwrap());
    let cell_bottom = i64::from(*cell_rows.last().unwrap());
    let tall_top = i64::from(*tall_rows.first().unwrap());
    let tall_bottom = i64::from(*tall_rows.last().unwrap());
    assert_eq!(
        tall_top - cell_top,
        i64::from(tall - cell),
        "the ink follows the taller baseline"
    );
    assert_eq!(tall_bottom - cell_bottom, i64::from(tall - cell));
    let ink = painter.shaped_ink(ARABIC, &style, &profile).unwrap();
    assert!(tall_top >= i64::from(tall) - i64::from(ink.above));
    assert!(tall_bottom < i64::from(tall) + i64::from(ink.below));
}

#[test]
fn cell_text_width_uses_the_shared_display_width() {
    let painter = Painter::new().unwrap();
    let profile = profile();
    let style = style(Font::A);
    for text in ["Latin", "漢字", "e\u{301}", "👨‍👩‍👧‍👦", "لا", "A\tB"] {
        let measured = painter.measure_cell_text(text, &style, &profile);
        assert_eq!(
            measured.width,
            u32::try_from(display_width(text)).unwrap() * 12,
            "cell width of {text:?}"
        );
    }
}
