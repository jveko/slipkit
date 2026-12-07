//! Text overflow: parsing, inheritance, cell truncation, raster and report.

#![cfg(feature = "builtin-profiles")]

use slipkit_core::layout::layout;
use slipkit_core::model::Overflow;
use slipkit_core::{Document, profile};

fn tm() -> slipkit_core::Profile {
    profile::by_id("TM-T88V").unwrap()
}

#[test]
fn overflow_parses_and_inherits() {
    let json = r#"{"schema":1,"root":{"type":"column","style":{"overflow":"clip"},
        "children":[{"type":"text","content":"x"},{"type":"text","content":"y","style":{"overflow":"ellipsis"}}]}}"#;
    let doc = Document::from_json(json).unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].style.overflow, Some(Overflow::Clip));
    assert!(!laid.leaves[0].style.wrap);
    assert_eq!(laid.leaves[1].style.overflow, Some(Overflow::Ellipsis));
}

#[test]
fn overflow_wrap_beats_wrap_false() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text","content":"a b",
        "style":{"wrap":false,"overflow":"wrap"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert!(laid.leaves[0].style.wrap);
}

#[test]
fn wrap_false_without_overflow_keeps_the_error() {
    // This document is a fatal geometry case; it must still fail.
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"012345678901234567890123456789012345678901234567890123456789",
        "style":{"width":"12ch","wrap":false}}}"#,
    )
    .unwrap();
    let error = slipkit_core::to_ops(&doc, &tm(), &slipkit_core::Options::default()).unwrap_err();
    assert_eq!(
        error.to_string(),
        "root: unsupported: a text line is wider than its box"
    );
}

#[test]
fn clip_cuts_a_long_line_to_its_box() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi Senja Special","style":{"width":"12ch","overflow":"clip"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["Kopi Senja S"]);
    assert!(laid.leaves[0].truncated);
}

#[test]
fn ellipsis_ends_a_long_line_with_three_periods() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi Senja Special","style":{"width":"12ch","overflow":"ellipsis"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["Kopi Senj..."]);
    assert!(laid.leaves[0].truncated);
}

#[test]
fn a_one_cell_ellipsis_box_shows_one_period() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi","style":{"width":"1ch","overflow":"ellipsis"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["."]);
}

#[test]
fn a_wide_character_is_not_split() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"漢字","style":{"width":"3ch","overflow":"clip"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["漢"]);
}

#[test]
fn a_two_cell_ellipsis_box_shows_two_periods() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi","style":{"width":"2ch","overflow":"ellipsis"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, [".."]);
}

#[test]
fn a_row_shrinks_a_long_word_under_clip() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","style":{"overflow":"clip"}},
        {"type":"text","content":"9.99","style":{"width":"36ch","flex_shrink":0}}]}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].width, 72);
    assert!(laid.leaves[0].truncated);
}

#[test]
fn a_wide_cluster_keeps_two_cells_as_min_content() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"漢字","style":{"overflow":"clip"}},
        {"type":"text","content":"9.99","style":{"width":"41ch","flex_shrink":0}}]}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].width, 24);
    assert_eq!(laid.leaves[0].lines, ["漢"]);
}

#[test]
fn an_ellipsis_row_shrinks_to_the_marker() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"row","children":[
        {"type":"text","content":"Kopi Senja","style":{"overflow":"ellipsis"}},
        {"type":"text","content":"9.99","style":{"width":"39ch","flex_shrink":0}}]}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].width, 36);
    assert_eq!(laid.leaves[0].lines, ["..."]);
}

#[test]
fn ellipsis_trims_a_space_before_the_marker() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi Senja","style":{"width":"8ch","overflow":"ellipsis"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["Kopi..."]);
}

#[test]
fn a_clipped_cell_is_reported() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi Senja Special","style":{"width":"12ch","overflow":"clip"}}}"#,
    )
    .unwrap();
    let lowered =
        slipkit_core::lower(&doc, &tm(), &slipkit_core::Options::default(), None).unwrap();
    assert!(matches!(
        lowered.report.substitutions[0].kind,
        slipkit_core::SubstitutionKind::TextClipped
    ));
    assert_eq!(lowered.report.substitutions[0].node, "root");
}

#[test]
fn a_fitting_text_with_overflow_reports_nothing() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi","style":{"width":"10ch","overflow":"ellipsis"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["Kopi"]);
    assert!(!laid.leaves[0].truncated);
    let lowered =
        slipkit_core::lower(&doc, &tm(), &slipkit_core::Options::default(), None).unwrap();
    assert!(lowered.report.substitutions.is_empty());
}

#[test]
fn a_clip_box_past_the_grid_is_still_an_error() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text","content":"abc",
        "style":{"width":600,"overflow":"clip"}}}"#,
    )
    .unwrap();
    let error = slipkit_core::to_ops(&doc, &tm(), &slipkit_core::Options::default()).unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert!(
        error
            .to_string()
            .contains("a text box is wider than the print grid")
    );
}

#[test]
fn text_exactly_at_its_box_is_not_truncated() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi Senja","style":{"width":"10ch","overflow":"ellipsis"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["Kopi Senja"]);
    assert!(!laid.leaves[0].truncated);
    let lowered =
        slipkit_core::lower(&doc, &tm(), &slipkit_core::Options::default(), None).unwrap();
    assert!(lowered.report.substitutions.is_empty());
}

#[test]
fn an_ellipsis_box_past_the_grid_is_still_an_error() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text","content":"abc",
        "style":{"width":600,"overflow":"ellipsis"}}}"#,
    )
    .unwrap();
    let error = slipkit_core::to_ops(&doc, &tm(), &slipkit_core::Options::default()).unwrap_err();
    assert_eq!(error.path(), Some("root"));
    assert!(
        error
            .to_string()
            .contains("a text box is wider than the print grid")
    );
}

#[test]
fn a_full_width_clipped_box_prints() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi","style":{"width":"42ch","overflow":"clip"}}}"#,
    )
    .unwrap();
    slipkit_core::to_ops(&doc, &tm(), &slipkit_core::Options::default()).unwrap();
}

#[test]
fn a_narrow_ellipsis_row_keeps_the_marker_as_min_content() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"row","style":{"width":"2ch"},"children":[
        {"type":"text","content":"Kopi Senja","style":{"overflow":"ellipsis"}},
        {"type":"text","content":"x","style":{"width":"1ch","flex_shrink":0}}]}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].width, 36);
    assert_eq!(laid.leaves[0].lines, ["..."]);
}

#[test]
fn a_clip_box_narrower_than_one_magnified_cell_prints_empty() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text","content":"Kopi Senja",
        "style":{"overflow":"clip","size":[2,2],"width":20}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, [""]);
    assert!(laid.leaves[0].truncated);
    let lowered =
        slipkit_core::lower(&doc, &tm(), &slipkit_core::Options::default(), None).unwrap();
    assert!(matches!(
        lowered.report.substitutions[0].kind,
        slipkit_core::SubstitutionKind::TextClipped
    ));
}

#[test]
fn a_narrow_magnified_box_prints_empty_on_a_58mm_profile() {
    for id in ["generic-58mm", "POS-5890"] {
        let doc = Document::from_json(
            r#"{"schema":1,"root":{"type":"text","content":"Kopi Senja",
            "style":{"overflow":"ellipsis","size":[2,2],"width":"5%"}}}"#,
        )
        .unwrap();
        let profile = profile::by_id(id).unwrap();
        let laid = layout(&doc, &profile);
        assert_eq!(laid.leaves[0].lines, [""], "{id}");
        assert!(laid.leaves[0].truncated, "{id}");
        let lowered =
            slipkit_core::lower(&doc, &profile, &slipkit_core::Options::default(), None).unwrap();
        assert!(matches!(
            lowered.report.substitutions[0].kind,
            slipkit_core::SubstitutionKind::TextEllipsized
        ));
    }
}

#[test]
fn a_zero_width_clip_box_prints_empty() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text","content":"Kopi",
        "style":{"width":"0ch","overflow":"clip"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, [""]);
    assert!(laid.leaves[0].truncated);
    let lowered =
        slipkit_core::lower(&doc, &tm(), &slipkit_core::Options::default(), None).unwrap();
    assert!(matches!(
        lowered.report.substitutions[0].kind,
        slipkit_core::SubstitutionKind::TextClipped
    ));
}

#[test]
fn a_cut_first_line_and_a_fitting_second_line_report_the_clip() {
    let doc = Document::from_json(
        r#"{"schema":1,"root":{"type":"text","content":"Kopi Senja Special\nok",
        "style":{"width":"12ch","overflow":"clip"}}}"#,
    )
    .unwrap();
    let laid = layout(&doc, &tm());
    assert_eq!(laid.leaves[0].lines, ["Kopi Senja S", "ok"]);
    assert!(laid.leaves[0].truncated);
    let lowered =
        slipkit_core::lower(&doc, &tm(), &slipkit_core::Options::default(), None).unwrap();
    assert!(matches!(
        lowered.report.substitutions[0].kind,
        slipkit_core::SubstitutionKind::TextClipped
    ));
}
