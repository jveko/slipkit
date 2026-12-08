//! The raw node through the facade.

#![cfg(all(
    feature = "preview",
    feature = "builtin-profiles",
    feature = "bundled-font",
    feature = "raster"
))]

use slipkit::{Document, Encoder, Error, RenderMode, profile};
use slipkit_core::protocol::Op;

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

#[test]
fn unknown_raw_bytes_do_not_change_the_preview() {
    let plain = document(
        r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},{"type":"text","content":"There"}]}}"#,
    );
    let with_raw = document(
        r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},
        {"type":"raw","escpos":"AA=="},
        {"type":"text","content":"There"}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    assert_eq!(
        Encoder::new(&profile).preview(&plain).unwrap(),
        Encoder::new(&profile).preview(&with_raw).unwrap()
    );
}

#[test]
fn a_truncated_raw_command_absorbs_the_first_reset_byte() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},
        {"type":"raw","escpos":"Gw=="},
        {"type":"text","content":"There"}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    let ops = slipkit_core::protocol::escpos::decode(&bytes, &profile);
    assert!(ops.contains(&Op::Unknown(vec![0x1B, 0x1C])), "{ops:?}");
    assert!(ops.contains(&Op::Text(String::from("."))), "{ops:?}");
    let png = Encoder::new(&profile).preview(&document).unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    assert_eq!(png, slipkit_render::render_png(&ops, &profile).unwrap());
}

#[test]
fn raw_bytes_survive_every_render_mode() {
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hi"},
        {"type":"raw","escpos":"AAECAw=="}]}}"#,
    );
    let profile = profile::by_id("TM-T88V").unwrap();
    for mode in [RenderMode::Auto, RenderMode::Raster, RenderMode::Native] {
        let output = Encoder::new(&profile).mode(mode).encode(&document).unwrap();
        assert!(
            output.bytes.windows(4).any(|window| window == [0, 1, 2, 3]),
            "{mode:?}"
        );
        assert_eq!(output.report.raw_commands.len(), 1, "{mode:?}");
        assert_eq!(
            output.report.raw_commands[0].node, "root.children[1]",
            "{mode:?}"
        );
        assert_eq!(output.report.raw_commands[0].bytes, 4, "{mode:?}");
    }
}

#[test]
fn fuzz_seeds_run_through_the_target_path() {
    let seed3 = document(include_str!("../../../fuzz/corpus/document/seed3.json"));
    let seed4 = document(include_str!("../../../fuzz/corpus/document/seed4.json"));
    let profiles = [
        profile::by_id("generic-80mm").unwrap(),
        profile::by_id("TM-T88V").unwrap(),
        profile::by_id("TSP100IV").unwrap(),
    ];
    for printer in &profiles {
        for mode in [RenderMode::Auto, RenderMode::Raster, RenderMode::Native] {
            Encoder::new(printer).mode(mode).encode(&seed3).unwrap();
        }
    }
    for printer in &profiles[..2] {
        for mode in [RenderMode::Auto, RenderMode::Raster, RenderMode::Native] {
            Encoder::new(printer).mode(mode).encode(&seed4).unwrap();
        }
    }
    for mode in [RenderMode::Auto, RenderMode::Raster, RenderMode::Native] {
        match Encoder::new(&profiles[2]).mode(mode).encode(&seed4) {
            Err(Error::Unsupported { path, reason }) => {
                assert_eq!(path.as_deref(), Some("root.children[0]"));
                assert!(reason.contains("StarPRNT"));
            }
            other => panic!("expected a StarPRNT error in {mode:?}, got {other:?}"),
        }
    }
}
