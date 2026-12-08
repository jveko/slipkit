//! The slipkit command line through the built binary.
use std::fs;
use std::io::{BufRead, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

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

/// Runs a command that must exit, so a parser regression fails instead of hanging.
fn run_bounded(args: &[&str]) -> std::process::Output {
    let mut child = Command::new(BIN)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if child.try_wait().unwrap().is_some() {
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("the command did not exit: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.wait_with_output().unwrap()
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

#[test]
fn emulator_usage_errors_exit_2() {
    let out = path_string(&scratch("emu-usage").join("jobs"));
    let idle = run_bounded(&["emu", "--port", "0", "--out", &out, "--idle-ms", "0"]);
    assert_eq!(idle.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&idle.stderr).contains("--idle-ms"));
    let size = run_bounded(&["emu", "--port", "0", "--out", &out, "--max-job-bytes", "0"]);
    assert_eq!(size.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&size.stderr).contains("--max-job-bytes"));
    let width = run_bounded(&[
        "emu",
        "--port",
        "0",
        "--out",
        &out,
        "--protocol",
        "escpos",
        "--width-dots",
        "0",
    ]);
    assert_eq!(width.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&width.stderr).contains("--width-dots"));
}

/// Kills the emulator when the test ends, including during a panic.
struct KillOnDrop(std::process::Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn the_emulator_arm_serves_a_job() {
    let dir = scratch("emu-arm");
    let out = dir.join("jobs");
    let mut child = KillOnDrop(
        Command::new(BIN)
            .args(["emu", "--port", "0", "--bind", "127.0.0.1"])
            .arg("--out")
            .arg(&out)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut stderr = std::io::BufReader::new(child.0.stderr.take().unwrap());
    let addr = loop {
        let mut line = String::new();
        assert!(
            stderr.read_line(&mut line).unwrap() > 0,
            "the emulator exited before it listened"
        );
        if let Some(text) = line.trim_end().strip_prefix("listening on ") {
            break text.parse::<std::net::SocketAddr>().unwrap();
        }
    };
    let profile = profile::by_id("generic-80mm").unwrap();
    let document =
        Document::from_json(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#).unwrap();
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document).unwrap();
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.write_all(&bytes).unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    let stdout = child.0.stdout.take().unwrap();
    let (sender, printed) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        let _ = reader.read_line(&mut line);
        let _ = sender.send(line);
    });
    let printed = printed
        .recv_timeout(Duration::from_secs(10))
        .expect("the emulator printed no path");
    assert!(!printed.is_empty(), "the emulator printed no path");
    assert_eq!(
        printed.trim_end(),
        out.join("job-0001.png").display().to_string()
    );
    assert_eq!(fs::read(out.join("job-0001.png")).unwrap(), expected);
}

#[test]
fn the_emulator_reports_startup_failures_with_context() {
    let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let held = held.local_addr().unwrap();
    let out = path_string(&scratch("emu-bind-failure").join("jobs"));
    let port = held.port().to_string();
    let output = run_bounded(&["emu", "--bind", "127.0.0.1", "--port", &port, "--out", &out]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains(&format!("cannot bind {held}")), "{stderr}");

    let dir = scratch("emu-folder-failure");
    let file = dir.join("not-a-folder");
    fs::write(&file, b"x").unwrap();
    let output = run_bounded(&["emu", "--port", "0", "--out", &path_string(&file)]);
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(&format!(
            "cannot use {} as the output folder",
            file.display()
        )),
        "{stderr}"
    );
}

#[test]
fn the_emulator_help_names_the_phone_case_and_the_default_profile() {
    let output = run(&["emu", "--help"]);
    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8_lossy(&output.stdout);
    assert!(help.contains("0.0.0.0"), "{help}");
    assert!(help.contains("phone"), "{help}");
    assert!(help.contains("alias"), "{help}");
    assert!(help.contains("default: generic-80mm"), "{help}");
    assert!(help.contains("1 GB"), "{help}");
}

#[test]
fn the_encode_summary_and_the_report_are_exact() {
    let dir = scratch("encode-summary");
    let out = dir.join("out.bin");
    let output = run(&[
        "encode",
        &path_string(&fixture()),
        "--profile",
        "TM-T88V",
        "-o",
        &path_string(&out),
    ]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "1 raster bands, 0 substitutions, 910 bytes\n"
    );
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
    assert!(output.stderr.is_empty(), "{output:?}");
    let json = fs::read_to_string(&report).unwrap();
    assert!(json.ends_with("}\n"), "{json:?}");
}

#[test]
fn invalid_standard_input_is_named() {
    let mut child = Command::new(BIN)
        .args(["preview", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"not json").unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("standard input:"), "{stderr}");
    assert!(!stderr.contains("-: "), "{stderr}");
}
