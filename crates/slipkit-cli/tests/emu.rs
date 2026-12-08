//! The virtual printer over a real socket.
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use slipkit::{Document, Encoder, UnknownSpan, profile};
use slipkit_cli::emu::{Config, Emulator, FileSink, Job, JobSink};

const WAIT: Duration = Duration::from_secs(10);

enum Event {
    Job(Job),
    Log(String),
}

struct Recorder {
    events: mpsc::Sender<Event>,
}

impl JobSink for Recorder {
    fn job(&mut self, job: Job) {
        let _ = self.events.send(Event::Job(job));
    }
    fn log(&mut self, line: &str) {
        let _ = self.events.send(Event::Log(line.to_owned()));
    }
}

/// Stops the emulator when it drops, including during a panic.
struct StopOnDrop<'a>(&'a Emulator);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn emu_config(profile_name: &str, test: &str) -> Config {
    let profile = profile::by_id(profile_name).unwrap();
    let mut config = Config::new(profile, scratch(test));
    config.bind = SocketAddr::from(([127, 0, 0, 1], 0));
    config
}

fn document() -> Document {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/receipt.json");
    Document::from_json(&fs::read_to_string(path).unwrap()).unwrap()
}

fn send(addr: SocketAddr, bytes: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream.write_all(bytes).unwrap();
    stream.shutdown(Shutdown::Write).unwrap();
    let mut reply = Vec::new();
    let _ = stream.read_to_end(&mut reply);
    reply
}

fn next_job(events: &Receiver<Event>) -> Job {
    loop {
        match events.recv_timeout(WAIT).expect("emulator sent no job") {
            Event::Job(job) => return job,
            Event::Log(_) => {}
        }
    }
}

fn next_log(events: &Receiver<Event>) -> String {
    loop {
        match events.recv_timeout(WAIT).expect("emulator sent no log") {
            Event::Log(line) => return line,
            Event::Job(_) => {}
        }
    }
}

fn run_file(config: Config, body: impl FnOnce(SocketAddr)) -> (String, String) {
    let out_dir = config.out_dir.clone();
    let emulator = Emulator::bind(config).unwrap();
    let addr = emulator.local_addr().unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut sink = FileSink::new(out_dir, &mut out, &mut err);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| emulator.run(&mut sink).unwrap());
        {
            let _guard = StopOnDrop(&emulator);
            body(addr);
        }
        running.join().unwrap();
    });
    (
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

fn run_recording(config: Config, body: impl FnOnce(SocketAddr, &Receiver<Event>)) {
    let (sender, events) = mpsc::channel();
    let emulator = Emulator::bind(config).unwrap();
    let addr = emulator.local_addr().unwrap();
    let mut sink = Recorder { events: sender };
    std::thread::scope(|scope| {
        let running = scope.spawn(|| emulator.run(&mut sink).unwrap());
        {
            let _guard = StopOnDrop(&emulator);
            body(addr, &events);
        }
        running.join().unwrap();
    });
}

#[test]
fn a_tcp_job_draws_the_library_preview() {
    for name in ["TM-T88V", "TSP100IV", "generic-80mm"] {
        let profile = profile::by_id(name).unwrap();
        let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
        let expected = Encoder::new(&profile).preview(&document()).unwrap();
        let config = emu_config(name, &format!("job-{name}"));
        let dir = config.out_dir.clone();
        run_file(config, |addr| {
            assert!(send(addr, &bytes).is_empty());
        });
        assert_eq!(fs::read(dir.join("job-0001.png")).unwrap(), expected);
    }
}

#[test]
fn unknown_bytes_are_logged_with_their_offset() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let base = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    let mut bytes = base.clone();
    bytes.extend_from_slice(&[0x1B, 0x69]);
    let at = base.len();
    let (out, err) = run_file(emu_config("TM-T88V", "unknown"), |addr| {
        let _ = send(addr, &bytes);
    });
    assert_eq!(err, format!("job-0001: unknown bytes at {at}: 1b 69\n"));
    let written = PathBuf::from(out.trim());
    assert_eq!(written.file_name().unwrap(), "job-0001.png");
    assert_eq!(fs::read(&written).unwrap(), expected);
}

#[test]
fn a_silent_command_between_runs_logs_both_at_their_offsets() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = [0x1B, 0x69, 0x1D, 0x68, 0x32, 0x1B, 0x69];
    let expected = Encoder::new(&profile).render(&bytes).unwrap().png;
    let config = emu_config("TM-T88V", "unknown-runs");
    let dir = config.out_dir.clone();
    let (_, err) = run_file(config, |addr| {
        assert!(send(addr, &bytes).is_empty());
    });
    assert_eq!(
        err,
        "job-0001: unknown bytes at 0: 1b 69\njob-0001: unknown bytes at 5: 1b 69\n"
    );
    assert_eq!(fs::read(dir.join("job-0001.png")).unwrap(), expected);
}

#[test]
fn an_idle_gap_splits_jobs() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    let mut config = emu_config("TM-T88V", "idle-split");
    config.idle = Duration::from_millis(100);
    config.connection_idle = Some(Duration::from_secs(10));
    run_recording(config, |addr, events| {
        let mut stream = TcpStream::connect(addr).unwrap();
        let started = Instant::now();
        stream.write_all(&bytes).unwrap();
        let first = match events.recv_timeout(Duration::from_secs(2)) {
            Ok(Event::Job(job)) => job,
            Ok(Event::Log(line)) => panic!("the emulator logged {line}"),
            Err(_) => panic!("the idle gap, not the connection timeout, must finish the job"),
        };
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(first.number, 1);
        assert_eq!(first.png, expected);
        stream.write_all(&bytes).unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut ignored = Vec::new();
        let _ = stream.read_to_end(&mut ignored);
        let second = next_job(events);
        assert_eq!(second.number, 2);
        assert_eq!(second.png, expected);
    });
}

#[test]
fn a_never_sending_connection_is_closed() {
    let mut config = emu_config("TM-T88V", "silent");
    config.idle = Duration::from_millis(100);
    config.connection_idle = Some(Duration::from_millis(150));
    run_recording(config, |addr, events| {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut reply = Vec::new();
        stream
            .read_to_end(&mut reply)
            .expect("the emulator closes the connection");
        assert!(reply.is_empty());
        assert!(events.try_recv().is_err());
    });
}

#[test]
fn a_zero_connection_idle_keeps_the_job_timeout() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    let mut config = emu_config("TM-T88V", "zero-connection-idle");
    config.idle = Duration::from_millis(100);
    config.connection_idle = Some(Duration::ZERO);
    run_recording(config, |addr, events| {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(&bytes).unwrap();
        let job = next_job(events);
        assert_eq!(job.number, 1);
        assert_eq!(job.png, expected);
    });
}

#[test]
fn a_finished_job_does_not_trip_the_time_limit_of_the_next_job() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    let mut config = emu_config("TM-T88V", "time-reset");
    config.idle = Duration::from_millis(200);
    config.max_job_time = Some(Duration::from_millis(100));
    config.connection_idle = Some(Duration::from_secs(10));
    run_recording(config, |addr, events| {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(&bytes).unwrap();
        let first = next_job(events);
        assert_eq!(first.number, 1);
        assert_eq!(first.png, expected);
        stream.write_all(&bytes).unwrap();
        let second = next_job(events);
        assert_eq!(second.number, 2);
        assert_eq!(second.png, expected);
    });
}

#[test]
fn a_held_connection_is_closed_and_the_waiting_client_is_served() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    let mut config = emu_config("TM-T88V", "held");
    config.idle = Duration::from_millis(200);
    config.connection_idle = Some(Duration::from_millis(300));
    run_recording(config, |addr, events| {
        let mut first = TcpStream::connect(addr).unwrap();
        first.write_all(&bytes).unwrap();
        assert_eq!(next_job(events).number, 1);
        assert!(send(addr, &bytes).is_empty());
        let second = next_job(events);
        assert_eq!(second.number, 2);
        assert_eq!(second.png, expected);
    });
}

#[test]
fn over_limit_jobs_are_discarded() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let small_document =
        Document::from_json(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#).unwrap();
    let small = Encoder::new(&profile)
        .encode(&small_document)
        .unwrap()
        .bytes;
    let small_preview = Encoder::new(&profile).preview(&small_document).unwrap();

    let mut over = emu_config("TM-T88V", "limit-size-over");
    over.max_job_bytes = 32;
    run_recording(over, |addr, events| {
        let _ = send(addr, &[b'A'; 33]);
        assert!(next_log(events).contains("larger than 32 bytes, discarded"));
        let _ = send(addr, &small);
        let next = next_job(events);
        assert_eq!(next.number, 2);
        assert_eq!(next.png, small_preview);
    });

    let mut at = emu_config("TM-T88V", "limit-size-at");
    at.max_job_bytes = 8;
    let dir = at.out_dir.clone();
    run_file(at, |addr| {
        let _ = send(addr, b"AAAAAAAA");
    });
    assert!(dir.join("job-0001.png").exists());

    let mut slow = emu_config("TM-T88V", "limit-time");
    slow.max_job_time = Some(Duration::from_nanos(100));
    slow.idle = Duration::from_secs(1);
    run_recording(slow, |addr, events| {
        let _ = send(addr, b"AB");
        assert!(next_log(events).contains("took longer than"));
        assert!(events.try_recv().is_err());
    });
}

#[test]
fn a_slow_drip_job_is_discarded_by_the_time_limit() {
    let mut config = emu_config("TM-T88V", "slow-drip");
    config.max_job_time = Some(Duration::from_millis(200));
    config.idle = Duration::from_secs(10);
    config.connection_idle = Some(Duration::from_secs(60));
    run_recording(config, |addr, events| {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.write_all(b"A").unwrap();
        let mut discarded = false;
        for _ in 0..40 {
            match events.recv_timeout(Duration::from_millis(50)) {
                Ok(Event::Log(line)) if line.contains("took longer than") => {
                    discarded = true;
                    break;
                }
                Ok(_) => {}
                Err(_) => {
                    let _ = stream.write_all(b"A");
                }
            }
        }
        assert!(discarded, "the time limit is logged");
        let mut reply = Vec::new();
        stream
            .read_to_end(&mut reply)
            .expect("the emulator closes the connection");
        assert!(reply.is_empty());
        assert!(events.try_recv().is_err());
    });
}

#[test]
fn a_render_error_is_logged_and_the_next_job_is_served() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let feeds = vec![r#"{"type":"feed","lines":255}"#; 300].join(",");
    let tall = Document::from_json(&format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[{feeds}]}}}}"#
    ))
    .unwrap();
    let tall_bytes = Encoder::new(&profile).encode(&tall).unwrap().bytes;
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    run_recording(emu_config("TM-T88V", "render-error"), |addr, events| {
        let _ = send(addr, &tall_bytes);
        assert!(next_log(events).contains("cannot render: the page is taller than 65535 dots"));
        let _ = send(addr, &bytes);
        assert_eq!(next_job(events).png, expected);
    });
}

#[test]
fn a_reset_connection_keeps_the_bytes_it_sent() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document()).unwrap();
    let mut job = vec![0x10, 0x04, 0x01];
    job.extend_from_slice(&bytes);
    let split = 1 + bytes.len() / 2;
    let mut config = emu_config("TM-T88V", "reset");
    config.idle = Duration::from_secs(10);
    config.connection_idle = Some(Duration::from_secs(60));
    run_recording(config, |addr, events| {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.write_all(&job[..split]).unwrap();
        assert_eq!(
            next_log(events),
            "job-0001: answered DLE EOT 1 at 0 with 12"
        );
        stream.write_all(&job[split..]).unwrap();
        drop(stream);
        let served = next_job(events);
        assert_eq!(served.number, 1);
        assert_eq!(served.png, expected);
    });
}

#[test]
fn stop_returns_the_loop() {
    let emulator = Emulator::bind(emu_config("TM-T88V", "stop-accepting")).unwrap();
    let (sender, _events) = mpsc::channel();
    let mut sink = Recorder { events: sender };
    let _guard = StopOnDrop(&emulator);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| emulator.run(&mut sink).unwrap());
        emulator.stop();
        running.join().unwrap();
    });
}

#[test]
fn stop_returns_while_a_connection_is_reading() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let mut config = emu_config("TM-T88V", "stop-reading");
    config.idle = Duration::from_millis(100);
    config.connection_idle = Some(Duration::from_secs(60));
    let emulator = Emulator::bind(config).unwrap();
    let addr = emulator.local_addr().unwrap();
    let (sender, events) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let mut sink = Recorder { events: sender };
    let _guard = StopOnDrop(&emulator);
    std::thread::scope(|scope| {
        let running = scope.spawn(|| {
            emulator.run(&mut sink).unwrap();
            let _ = done.send(());
        });
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(&bytes).unwrap();
        assert_eq!(next_job(&events).number, 1);
        let started = std::time::Instant::now();
        emulator.stop();
        finished
            .recv_timeout(WAIT)
            .expect("the loop returns after stop");
        assert!(started.elapsed() < WAIT);
        running.join().unwrap();
    });
}

#[test]
fn bind_rejects_a_zero_idle() {
    let mut config = emu_config("TM-T88V", "zero-idle");
    config.idle = Duration::ZERO;
    let error = Emulator::bind(config).err().expect("zero idle is rejected");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
}

#[test]
fn file_sink_writes_atomically_and_prints_the_path() {
    let dir = scratch("sink");
    let mut out = Vec::new();
    let mut err = Vec::new();
    {
        let mut sink = FileSink::new(dir.clone(), &mut out, &mut err);
        sink.job(Job {
            number: 1,
            png: vec![1, 2, 3],
            unknown: vec![UnknownSpan {
                at: 4,
                bytes: (0u8..20).collect(),
            }],
        });
    }
    assert_eq!(
        String::from_utf8(out).unwrap(),
        format!("{}\n", dir.join("job-0001.png").display())
    );
    assert_eq!(fs::read(dir.join("job-0001.png")).unwrap(), [1, 2, 3]);
    assert!(!dir.join("job-0001.png.tmp").exists());
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "job-0001: unknown bytes at 4: 00 01 02 03 04 05 06 07 08 09 0a 0b 0c 0d 0e 0f ... (20 bytes)\n"
    );
}

#[test]
fn file_sink_removes_the_temp_file_when_the_rename_fails() {
    let dir = scratch("sink-rename");
    fs::create_dir(dir.join("job-0001.png")).unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    {
        let mut sink = FileSink::new(dir.clone(), &mut out, &mut err);
        sink.job(Job {
            number: 1,
            png: vec![1],
            unknown: Vec::new(),
        });
    }
    assert!(out.is_empty());
    assert!(!dir.join("job-0001.png.tmp").exists());
    assert!(String::from_utf8(err).unwrap().contains("cannot write"));
}

fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let bytes = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let value = (u32::from(bytes[0]) << 16) | (u32::from(bytes[1]) << 8) | u32::from(bytes[2]);
        out.push(ALPHABET[(value >> 18) as usize & 63] as char);
        out.push(ALPHABET[(value >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[(value >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[value as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

fn raster_document() -> Document {
    let mut raster = vec![0x1D, 0x76, 0x30, 0x00, 0x48, 0x00, 0x08, 0x00];
    raster.extend_from_slice(&[0x10, 0x04, 0x01]);
    raster.resize(8 + 72 * 8, 0);
    Document::from_json(&format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[{{"type":"raw","escpos":"{}"}}]}}}}"#,
        base64(&raster)
    ))
    .unwrap()
}

#[test]
fn a_raster_payload_with_a_status_pattern_is_answered_and_drawn_unchanged() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = raster_document();
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&document).unwrap();
    let at = bytes
        .windows(3)
        .position(|window| window == [0x10, 0x04, 0x01])
        .unwrap();
    let config = emu_config("TM-T88V", "status-raster");
    let dir = config.out_dir.clone();
    let (_, err) = run_file(config, |addr| {
        assert_eq!(send(addr, &bytes), vec![0x12]);
    });
    assert_eq!(
        err,
        format!("job-0001: answered DLE EOT 1 at {at} with 12\n")
    );
    assert_eq!(fs::read(dir.join("job-0001.png")).unwrap(), expected);
}

#[test]
fn a_star_status_request_is_logged_and_not_answered() {
    let config = emu_config("TSP100IV", "status-star");
    run_recording(config, |addr, events| {
        assert!(send(addr, &[0x1B, 0x06, 0x01]).is_empty());
        assert_eq!(
            next_log(events),
            "job-0001: Star status query ESC ACK SOH at 0 not answered"
        );
    });
}

#[test]
fn a_star_profile_does_not_answer_esc_pos_status_queries() {
    let config = emu_config("TSP100IV", "status-star-escpos");
    run_file(config, |addr| {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
            .write_all(&[0x10, 0x04, 0x01, 0x1D, 0x72, 0x01])
            .unwrap();
        stream.shutdown(Shutdown::Write).unwrap();
        let mut reply = Vec::new();
        let result = stream.read_to_end(&mut reply);
        assert!(match result {
            Ok(_) => true,
            Err(error) => matches!(
                error.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ),
        });
        assert!(reply.is_empty());
    });
}

#[test]
fn a_star_status_query_in_an_esc_pos_job_is_only_unknown_bytes() {
    let (_, err) = run_file(emu_config("TM-T88V", "star-guard"), |addr| {
        let _ = send(addr, &[0x1B, 0x06, 0x01]);
    });
    assert!(err.contains("unknown bytes at 0: 1b 06 01"));
    assert!(!err.contains("Star status query"));
}
