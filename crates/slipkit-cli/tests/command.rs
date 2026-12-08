//! The slipkit command line through the built binary.
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use slipkit::{Document, Encoder, RenderMode, profile};

const BIN: &str = env!("CARGO_BIN_EXE_slipkit");

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/receipt.json")
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(BIN).args(args).output().unwrap()
}

fn document() -> Document {
    Document::from_json(&fs::read_to_string(fixture()).unwrap()).unwrap()
}

fn path_string(path: &Path) -> String {
    path.to_str().unwrap().to_owned()
}

#[test]
fn preview_writes_the_library_png() {
    for name in ["TM-T88V", "TSP100IV", "generic-80mm"] {
        let profile = profile::by_id(name).unwrap();
        let expected = Encoder::new(&profile).preview(&document()).unwrap();
        let out = scratch(&format!("preview-{name}")).join("out.png");
        let output = run(&[
            "preview",
            &path_string(&fixture()),
            "--profile",
            name,
            "-o",
            &path_string(&out),
        ]);
        assert!(output.status.success(), "{name}: {output:?}");
        assert_eq!(fs::read(&out).unwrap(), expected);
    }
}

#[test]
fn encode_writes_the_library_bytes_and_report() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let expected = Encoder::new(&profile).encode(&document()).unwrap();
    let dir = scratch("encode");
    let out = dir.join("out.bin");
    let report = dir.join("report.json");
    let output = run(&[
        "encode",
        &path_string(&fixture()),
        "--profile",
        "TM-T88V",
        "-o",
        &path_string(&out),
        "--report",
        &path_string(&report),
    ]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(&out).unwrap(), expected.bytes);
    let written: serde_json::Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(written, serde_json::to_value(&expected.report).unwrap());

    let summary = run(&["encode", &path_string(&fixture()), "--profile", "TM-T88V"]);
    assert!(summary.status.success(), "{summary:?}");
    assert_eq!(summary.stdout, expected.bytes);
    assert!(String::from_utf8_lossy(&summary.stderr).contains("raster bands"));
}

#[test]
fn profile_selection_covers_find_json_generic_and_defaults() {
    let base = profile::by_id("TM-T88V").unwrap();
    let dir = scratch("profiles");
    let out = dir.join("out.bin");
    let wanted = Encoder::new(&base).encode(&document()).unwrap().bytes;

    let json = dir.join("profile.json");
    fs::write(&json, serde_json::to_string(&base).unwrap()).unwrap();
    let output = run(&[
        "encode",
        &path_string(&fixture()),
        "--profile-json",
        &path_string(&json),
        "-o",
        &path_string(&out),
    ]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(&out).unwrap(), wanted);

    let output = run(&[
        "encode",
        &path_string(&fixture()),
        "--profile",
        "Epson TM-T88V",
        "-o",
        &path_string(&out),
    ]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(&out).unwrap(), wanted);

    let generic = profile::generic(576, profile::Protocol::EscPos).unwrap();
    let wanted = Encoder::new(&generic).encode(&document()).unwrap().bytes;
    let output = run(&[
        "encode",
        &path_string(&fixture()),
        "--protocol",
        "escpos",
        "-o",
        &path_string(&out),
    ]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(&out).unwrap(), wanted);

    let bundled = profile::by_id("generic-80mm").unwrap();
    let wanted = Encoder::new(&bundled).encode(&document()).unwrap().bytes;
    let output = run(&["encode", &path_string(&fixture()), "-o", &path_string(&out)]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(fs::read(&out).unwrap(), wanted);
}

#[test]
fn mode_overrides_the_options_file() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let dir = scratch("mode");
    let options = dir.join("options.json");
    fs::write(&options, r#"{"mode":"native"}"#).unwrap();
    let out = dir.join("raster.png");
    let output = run(&[
        "preview",
        &path_string(&fixture()),
        "--profile",
        "TM-T88V",
        "--options",
        &path_string(&options),
        "--mode",
        "raster",
        "-o",
        &path_string(&out),
    ]);
    assert!(output.status.success(), "{output:?}");
    let expected = Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .preview(&document())
        .unwrap();
    assert_eq!(fs::read(&out).unwrap(), expected);

    let bytes = dir.join("out.bin");
    let output = run(&[
        "encode",
        &path_string(&fixture()),
        "--profile",
        "TM-T88V",
        "--mode",
        "raster",
        "-o",
        &path_string(&bytes),
    ]);
    assert!(output.status.success(), "{output:?}");
    let expected = Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .encode(&document())
        .unwrap()
        .bytes;
    assert_eq!(fs::read(&bytes).unwrap(), expected);
}

#[test]
fn the_options_file_is_read() {
    let dir = scratch("options");
    let options = dir.join("options.json");
    fs::write(&options, r#"{"mode":"native"}"#).unwrap();
    let output = run(&[
        "preview",
        &path_string(&fixture()),
        "--profile",
        "TM-T88V",
        "--options",
        &path_string(&options),
    ]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains("unsupported"));
}

#[test]
fn usage_errors_exit_2_and_runtime_errors_exit_1() {
    let usage = run(&["preview", "--nope", &path_string(&fixture())]);
    assert_eq!(usage.status.code(), Some(2));

    let missing = run(&["preview", "no-such-file.json"]);
    assert_eq!(missing.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(stderr.starts_with("slipkit: "));
    assert!(stderr.contains("no-such-file.json"));

    let bad = scratch("invalid").join("bad.json");
    fs::write(
        &bad,
        r#"{"schema":1,"root":{"type":"text","content":"x","style":{"size":[0,2]}}}"#,
    )
    .unwrap();
    let invalid = run(&["preview", &path_string(&bad), "--profile", "TM-T88V"]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("root.style.size"));

    let width = run(&["encode", &path_string(&fixture()), "--width-dots", "384"]);
    assert_eq!(width.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&width.stderr).contains("--protocol"));

    let both = run(&[
        "encode",
        &path_string(&fixture()),
        "--profile",
        "TM-T88V",
        "--protocol",
        "escpos",
    ]);
    assert_eq!(both.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&both.stderr).contains("cannot be used with"));
}

#[test]
fn stdin_and_stdout() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    let mut child = Command::new(BIN)
        .args(["preview", "-", "--profile", "TM-T88V"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&fs::read(fixture()).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, expected);
}
