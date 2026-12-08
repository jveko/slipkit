//! Shared test rig for the CLI tests.
//!
//! Each test binary uses part of this rig, so unused items are allowed here.
#![allow(dead_code)]
#![allow(missing_docs)]

use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use slipkit::{Document, profile};
use slipkit_cli::emu::{Config, Emulator, Job, JobSink};

pub(crate) const WAIT: Duration = Duration::from_secs(10);

pub(crate) enum Event {
    Job(Job),
    Log(String),
}

pub(crate) struct Recorder {
    pub(crate) events: Sender<Event>,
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
pub(crate) struct StopOnDrop<'a>(pub(crate) &'a Emulator);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.stop();
    }
}

pub(crate) fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

pub(crate) fn emu_config(profile_name: &str, test: &str) -> Config {
    let profile = profile::by_id(profile_name).unwrap();
    let mut config = Config::new(profile, scratch(test));
    config.bind = SocketAddr::from(([127, 0, 0, 1], 0));
    config
}

pub(crate) fn document() -> Document {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/receipt.json");
    Document::from_json(&fs::read_to_string(path).unwrap()).unwrap()
}

pub(crate) fn next_job(events: &Receiver<Event>) -> Job {
    loop {
        match events.recv_timeout(WAIT).expect("emulator sent no job") {
            Event::Job(job) => return job,
            Event::Log(_) => {}
        }
    }
}

pub(crate) fn next_log(events: &Receiver<Event>) -> String {
    loop {
        match events.recv_timeout(WAIT).expect("emulator sent no log") {
            Event::Log(line) => return line,
            Event::Job(_) => {}
        }
    }
}

pub(crate) fn run_recording(config: Config, body: impl FnOnce(SocketAddr, &Receiver<Event>)) {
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
