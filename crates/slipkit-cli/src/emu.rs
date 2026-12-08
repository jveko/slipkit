//! The slipkit virtual printer.
//!
//! [`Emulator`] listens on a TCP port, reads one job per connection or per idle
//! gap, decodes the bytes with a profile's protocol, and hands each job's PNG to
//! a [`JobSink`]. It uses blocking standard I/O and serves one connection at a
//! time, so a second client waits until the first connection ends or idles out.
//! Reads and writes have the same timeout, so a client that never reads its
//! status replies cannot hold the printer.
//!
//! The emulator answers the ESC/POS status queries `DLE EOT 1` to `4` and
//! `GS r 1`, `2`, `49` and `50` with a healthy reply when the profile speaks
//! ESC/POS. It does not answer Star status queries: the StarIO classic driver
//! expects a model handshake and a checked block, and StarIO10 finds printers
//! over UDP and reads status on port 9101.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use slipkit::profile::Protocol;
use slipkit::{Encoder, Profile, UnknownSpan};

/// Silence that ends a job in a [`Config`] from [`Config::new`].
pub const DEFAULT_IDLE_MS: u64 = 500;

/// Silence after which a connection closes in a [`Config`] from [`Config::new`].
pub const DEFAULT_CONNECTION_IDLE_MS: u64 = 90_000;

/// Largest job accepted by a [`Config`] from [`Config::new`].
pub const DEFAULT_MAX_JOB_BYTES: usize = 8 * 1024 * 1024;

/// Longest a job may take in a [`Config`] from [`Config::new`].
pub const DEFAULT_MAX_JOB_MS: u64 = 10_000;

/// Most `unknown bytes` lines and most `answered` lines one job logs.
///
/// A job at the size limit can produce millions of either. Past this count the
/// sink gets one summary line instead.
const LOG_LINES: usize = 64;

/// Everything a virtual printer needs to run.
///
/// [`Emulator::bind`] creates the output folder and rejects a zero `idle` with
/// [`std::io::ErrorKind::InvalidInput`]. A zero `connection_idle` is treated as
/// `None`: the connection stays open.
pub struct Config {
    /// Profile whose protocol decodes each job and whose paper draws it.
    pub profile: Profile,
    /// Address to listen on.
    pub bind: SocketAddr,
    /// Folder for job images. Created when missing.
    pub out_dir: PathBuf,
    /// Silence that ends a job. At least 1 ms.
    pub idle: Duration,
    /// Silence after which an established connection closes. `None` keeps it
    /// open.
    pub connection_idle: Option<Duration>,
    /// Largest job accepted, in bytes. At least 1.
    pub max_job_bytes: usize,
    /// Longest a single job may take. `None` means no limit.
    pub max_job_time: Option<Duration>,
}

impl Config {
    /// A loopback 9100 listener with the default timeouts and limits.
    pub fn new(profile: Profile, out_dir: PathBuf) -> Self {
        Self {
            profile,
            bind: SocketAddr::from(([127, 0, 0, 1], 9100)),
            out_dir,
            idle: Duration::from_millis(DEFAULT_IDLE_MS),
            connection_idle: Some(Duration::from_millis(DEFAULT_CONNECTION_IDLE_MS)),
            max_job_bytes: DEFAULT_MAX_JOB_BYTES,
            max_job_time: Some(Duration::from_millis(DEFAULT_MAX_JOB_MS)),
        }
    }
}

/// One finished job.
pub struct Job {
    /// 1-based job number of the running emulator.
    ///
    /// A discarded job consumes its number, so the images in one session can
    /// have gaps.
    pub number: u64,
    /// The PNG image.
    pub png: Vec<u8>,
    /// Runs the decoder did not understand.
    pub unknown: Vec<UnknownSpan>,
}

/// Receives what the emulator finishes.
pub trait JobSink {
    /// One finished job, drawn.
    fn job(&mut self, job: Job);

    /// One line for the operator.
    fn log(&mut self, line: &str);
}

/// Writes each job as `job-NNNN.png` under one folder and prints its path.
///
/// Path lines go to `out`. Log lines go to `err`: at most 64 `unknown bytes`
/// lines per job, then one line with the count of the runs not shown. Each image
/// is written as `<name>.tmp` and renamed, so an interrupted write never leaves a
/// truncated PNG.
pub struct FileSink<W: Write, E: Write> {
    out_dir: PathBuf,
    out: W,
    err: E,
}

impl<W: Write, E: Write> FileSink<W, E> {
    /// Writes images under `out_dir`, paths to `out`, and log lines to `err`.
    pub fn new(out_dir: PathBuf, out: W, err: E) -> Self {
        Self { out_dir, out, err }
    }
}

impl<W: Write, E: Write> JobSink for FileSink<W, E> {
    fn job(&mut self, job: Job) {
        for span in job.unknown.iter().take(LOG_LINES) {
            let _ = writeln!(
                self.err,
                "job-{:04}: unknown bytes at {}: {}",
                job.number,
                span.at,
                hex(&span.bytes)
            );
        }
        if job.unknown.len() > LOG_LINES {
            let _ = writeln!(
                self.err,
                "job-{:04}: {} more unknown runs not shown",
                job.number,
                job.unknown.len() - LOG_LINES
            );
        }
        let name = format!("job-{:04}.png", job.number);
        let path = self.out_dir.join(&name);
        let temp = self.out_dir.join(format!("{name}.tmp"));
        match std::fs::write(&temp, &job.png).and_then(|()| std::fs::rename(&temp, &path)) {
            Ok(()) => {
                let _ = writeln!(self.out, "{}", path.display());
            }
            Err(error) => {
                let _ = std::fs::remove_file(&temp);
                let _ = writeln!(
                    self.err,
                    "job-{:04}: cannot write {}: {error}",
                    job.number,
                    path.display()
                );
            }
        }
        let _ = self.out.flush();
        let _ = self.err.flush();
    }

    fn log(&mut self, line: &str) {
        let _ = writeln!(self.err, "{line}");
        let _ = self.err.flush();
    }
}

/// A printer that draws every job it receives.
pub struct Emulator {
    config: Config,
    listener: TcpListener,
    stop: AtomicBool,
    wake: SocketAddr,
}

impl Emulator {
    /// Binds the listener and creates the output folder.
    ///
    /// # Errors
    ///
    /// Returns an error naming the address when the listener cannot bind,
    /// one naming the path when the output folder cannot be created, and
    /// [`std::io::ErrorKind::InvalidInput`] when `idle` is zero.
    pub fn bind(config: Config) -> std::io::Result<Self> {
        if config.idle.is_zero() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "idle must be at least 1 ms",
            ));
        }
        let mut config = config;
        config.connection_idle = config.connection_idle.filter(|limit| !limit.is_zero());
        let listener = TcpListener::bind(config.bind).map_err(|error| {
            std::io::Error::new(
                error.kind(),
                format!("cannot bind {}: {error}", config.bind),
            )
        })?;
        std::fs::create_dir_all(&config.out_dir).map_err(|error| {
            std::io::Error::new(
                error.kind(),
                format!(
                    "cannot use {} as the output folder: {error}",
                    config.out_dir.display()
                ),
            )
        })?;
        let wake = wake_address(listener.local_addr()?);
        Ok(Self {
            config,
            listener,
            stop: AtomicBool::new(false),
            wake,
        })
    }

    /// The address the listener is bound to, including an ephemeral port.
    ///
    /// # Errors
    ///
    /// Returns the error from the listener's address lookup.
    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Accepts connections until [`Emulator::stop`] is called.
    ///
    /// Each finished job goes to `sink`. A render failure is logged and the
    /// emulator keeps serving. A status reply that cannot be written is logged
    /// and its connection closes, with the buffered job drawn first.
    ///
    /// # Errors
    ///
    /// Returns an accept error that is not [`std::io::ErrorKind::Interrupted`].
    pub fn run(&self, sink: &mut dyn JobSink) -> std::io::Result<()> {
        let mut number = 0u64;
        loop {
            if self.stop.load(Ordering::SeqCst) {
                return Ok(());
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if self.stop.load(Ordering::SeqCst) {
                        return Ok(());
                    }
                    self.serve(stream, sink, &mut number);
                }
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
        }
    }

    /// Asks a running loop to return. Safe from another thread.
    ///
    /// The loop checks the flag at the top, after each accept, and after each
    /// read or read timeout, so it returns within one read timeout of the call
    /// while a connection is open. The wake connection is attempted for at most
    /// 100 ms, so a full accept backlog cannot stall the call.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect_timeout(&self.wake, Duration::from_millis(100));
    }

    fn serve(&self, mut stream: TcpStream, sink: &mut dyn JobSink, number: &mut u64) {
        let timeout = match self.config.connection_idle {
            Some(limit) => limit.min(self.config.idle),
            None => self.config.idle,
        };
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));
        let peer = stream
            .peer_addr()
            .map(|address| address.to_string())
            .unwrap_or_else(|_| String::from("an unknown address"));
        let mut job = Vec::new();
        let mut started: Option<Instant> = None;
        let mut last_byte = Instant::now();
        let mut answers = Answers::default();
        loop {
            if self.stop.load(Ordering::SeqCst) {
                answers.summary(sink, *number);
                return;
            }
            if let (Some(start), Some(limit)) = (started, self.config.max_job_time)
                && start.elapsed() > limit
            {
                sink.log(&format!(
                    "job-{:04}: took longer than {} ms, discarded",
                    *number,
                    limit.as_millis()
                ));
                answers.summary(sink, *number);
                return;
            }
            let mut chunk = [0u8; 8192];
            match stream.read(&mut chunk) {
                Ok(0) => {
                    answers.summary(sink, *number);
                    finish(&mut job, &self.config.profile, *number, sink);
                    return;
                }
                Ok(read) => {
                    last_byte = Instant::now();
                    if job.is_empty() {
                        *number += 1;
                        started = Some(last_byte);
                        answers = Answers::default();
                    }
                    if job.len() + read > self.config.max_job_bytes {
                        sink.log(&format!(
                            "job-{:04}: larger than {} bytes, discarded",
                            *number, self.config.max_job_bytes
                        ));
                        answers.summary(sink, *number);
                        return;
                    }
                    let fresh = job.len();
                    job.extend_from_slice(&chunk[..read]);
                    if self.config.profile.protocol == Protocol::EscPos {
                        for answer in escpos_answers(&job, fresh) {
                            if let Err(error) = stream
                                .write_all(&[answer.reply])
                                .and_then(|()| stream.flush())
                            {
                                sink.log(&format!(
                                    "job-{:04}: cannot write the status reply: {error}",
                                    *number
                                ));
                                answers.summary(sink, *number);
                                finish(&mut job, &self.config.profile, *number, sink);
                                return;
                            }
                            answers.log(sink, *number, &answer);
                        }
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                    ) =>
                {
                    answers.summary(sink, *number);
                    finish(&mut job, &self.config.profile, *number, sink);
                    started = None;
                    if let Some(limit) = self.config.connection_idle
                        && last_byte.elapsed() >= limit
                    {
                        return;
                    }
                }
                Err(error) => {
                    if job.is_empty() {
                        sink.log(&format!("connection from {peer}: cannot read: {error}"));
                    } else {
                        sink.log(&format!(
                            "job-{:04}: cannot read from the client: {error}",
                            *number
                        ));
                    }
                    answers.summary(sink, *number);
                    finish(&mut job, &self.config.profile, *number, sink);
                    return;
                }
            }
        }
    }
}

/// The loopback address of a bound address's family, or the address itself.
fn wake_address(bound: SocketAddr) -> SocketAddr {
    let ip = match bound.ip() {
        IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
        IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
        ip => ip,
    };
    SocketAddr::new(ip, bound.port())
}

/// Hands the bytes buffered so far to the sink as one job.
fn finish(job: &mut Vec<u8>, profile: &Profile, number: u64, sink: &mut dyn JobSink) {
    if job.is_empty() {
        return;
    }
    let bytes = std::mem::take(job);
    match Encoder::new(profile).render(&bytes) {
        Ok(preview) => {
            if profile.protocol == Protocol::StarPrnt {
                for (at, name) in star_queries(&preview.unknown) {
                    sink.log(&format!(
                        "job-{number:04}: Star status query {name} at {at} not answered"
                    ));
                }
            }
            sink.job(Job {
                number,
                png: preview.png,
                unknown: preview.unknown,
            });
        }
        Err(error) => sink.log(&format!("job-{number:04}: {error}")),
    }
}

/// A status query answered with one byte.
struct Answer {
    at: usize,
    name: String,
    reply: u8,
}

/// The status answers of one job, with at most [`LOG_LINES`] reported.
#[derive(Default)]
struct Answers {
    shown: usize,
    hidden: usize,
}

impl Answers {
    /// Logs one answer, or counts it once [`LOG_LINES`] are shown.
    fn log(&mut self, sink: &mut dyn JobSink, number: u64, answer: &Answer) {
        if self.shown < LOG_LINES {
            sink.log(&format!(
                "job-{number:04}: answered {} at {} with {:02x}",
                answer.name, answer.at, answer.reply
            ));
            self.shown += 1;
        } else {
            self.hidden += 1;
        }
    }

    /// Logs the count of answers withheld since the last call, then clears it.
    fn summary(&mut self, sink: &mut dyn JobSink, number: u64) {
        if self.hidden > 0 {
            sink.log(&format!(
                "job-{number:04}: {} more answers not shown",
                self.hidden
            ));
            *self = Self::default();
        }
    }
}

/// The ESC/POS status queries completed by the bytes from index `fresh` on.
///
/// The scan starts two bytes before `fresh`, so a query split across reads is
/// answered once its last byte arrives and is not answered again.
fn escpos_answers(job: &[u8], fresh: usize) -> Vec<Answer> {
    let mut answers = Vec::new();
    let mut at = fresh.saturating_sub(2);
    while at + 2 < job.len() {
        let (name, reply) = match (job[at], job[at + 1], job[at + 2]) {
            (0x10, 0x04, n @ 1..=4) => (format!("DLE EOT {n}"), 0x12),
            (0x1D, 0x72, n @ (1 | 2 | 49 | 50)) => (format!("GS r {n}"), 0x00),
            _ => {
                at += 1;
                continue;
            }
        };
        answers.push(Answer { at, name, reply });
        at += 3;
    }
    answers
}

/// The StarPRNT status queries in the unknown runs, with their offsets.
fn star_queries(unknown: &[UnknownSpan]) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for span in unknown {
        for (offset, window) in span.bytes.windows(3).enumerate() {
            let name = match window {
                [0x1B, 0x06, 0x01] => "ESC ACK SOH",
                [0x1B, 0x1E, 0x61] => "ESC RS a",
                [0x1B, 0x23, 0x2A] => "ESC # *",
                [0x1B, 0x1D, 0x03] => "ESC GS ETX",
                _ => continue,
            };
            found.push((span.at + offset, name));
        }
    }
    found
}

/// Lowercase hex for one run, with the first 16 bytes and the run length.
fn hex(bytes: &[u8]) -> String {
    let shown = bytes.len().min(16);
    let mut text = bytes[..shown]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ");
    if bytes.len() > shown {
        text.push_str(&format!(" ... ({} bytes)", bytes.len()));
    }
    text
}
#[cfg(test)]
mod tests {
    use super::{
        Config, DEFAULT_CONNECTION_IDLE_MS, DEFAULT_IDLE_MS, DEFAULT_MAX_JOB_BYTES,
        DEFAULT_MAX_JOB_MS, escpos_answers, star_queries, wake_address,
    };
    use slipkit::UnknownSpan;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

    #[test]
    fn a_split_status_query_is_answered_once() {
        assert!(escpos_answers(&[0x10, 0x04], 2).is_empty());
        let answers = escpos_answers(&[0x10, 0x04, 0x01], 2);
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].at, 0);
        assert_eq!(answers[0].reply, 0x12);
        assert!(escpos_answers(&[0x10, 0x04, 0x01], 3).is_empty());
    }

    #[test]
    fn status_query_ranges_are_exact() {
        for bytes in [
            [0x10, 0x04, 0x00],
            [0x10, 0x04, 0x05],
            [0x1D, 0x72, 0x00],
            [0x1D, 0x72, 0x03],
            [0x1D, 0x72, 0x30],
        ] {
            assert!(escpos_answers(&bytes, 0).is_empty(), "{bytes:02x?}");
        }
        for bytes in [
            [0x10, 0x04, 0x01],
            [0x10, 0x04, 0x04],
            [0x1D, 0x72, 0x01],
            [0x1D, 0x72, 0x02],
            [0x1D, 0x72, 0x31],
            [0x1D, 0x72, 0x32],
        ] {
            assert_eq!(escpos_answers(&bytes, 0).len(), 1, "{bytes:02x?}");
        }
    }

    #[test]
    fn overlapping_prefixes_answer_the_inner_query() {
        let answers = escpos_answers(&[0x10, 0x10, 0x04, 0x01], 0);
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].at, 1);
        let answers = escpos_answers(&[0x1D, 0x10, 0x04, 0x01], 0);
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].at, 1);
    }

    #[test]
    fn adjacent_queries_are_each_answered() {
        let answers = escpos_answers(&[0x10, 0x04, 0x01, 0x1D, 0x72, 0x01], 0);
        assert_eq!(answers.len(), 2);
        assert_eq!(answers[0].at, 0);
        assert_eq!(answers[0].reply, 0x12);
        assert_eq!(answers[1].at, 3);
        assert_eq!(answers[1].reply, 0x00);
    }

    #[test]
    fn star_queries_carry_their_offsets() {
        let unknown = [UnknownSpan {
            at: 12,
            bytes: vec![
                0x1B, 0x06, 0x01, 0x00, 0x1B, 0x1E, 0x61, 0x00, 0x1B, 0x23, 0x2A, 0x00, 0x1B, 0x1D,
                0x03, 0x00,
            ],
        }];
        assert_eq!(
            star_queries(&unknown),
            vec![
                (12, "ESC ACK SOH"),
                (16, "ESC RS a"),
                (20, "ESC # *"),
                (24, "ESC GS ETX"),
            ]
        );
    }

    #[test]
    fn the_wake_address_is_loopback_of_the_bound_family() {
        let v4 = SocketAddr::from(([0, 0, 0, 0], 9100));
        assert_eq!(
            wake_address(v4),
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 9100)
        );
        let v6 = SocketAddr::from((Ipv6Addr::UNSPECIFIED, 9100));
        assert_eq!(
            wake_address(v6),
            SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 9100)
        );
        let given = SocketAddr::from(([192, 168, 1, 5], 9100));
        assert_eq!(wake_address(given), given);
        let given = SocketAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1)),
            9101,
        );
        assert_eq!(wake_address(given), given);
    }

    #[test]
    fn config_defaults_match_the_documented_values() {
        use std::path::PathBuf;
        use std::time::Duration;

        assert_eq!(DEFAULT_IDLE_MS, 500);
        assert_eq!(DEFAULT_CONNECTION_IDLE_MS, 90_000);
        assert_eq!(DEFAULT_MAX_JOB_BYTES, 8 * 1024 * 1024);
        assert_eq!(DEFAULT_MAX_JOB_MS, 10_000);

        let config = Config::new(
            slipkit::profile::by_id("TM-T88V").unwrap(),
            PathBuf::from("emu-out"),
        );
        assert_eq!(config.bind, SocketAddr::from(([127, 0, 0, 1], 9100)));
        assert_eq!(config.idle, Duration::from_millis(500));
        assert_eq!(config.connection_idle, Some(Duration::from_secs(90)));
        assert_eq!(config.max_job_bytes, 8 * 1024 * 1024);
        assert_eq!(config.max_job_time, Some(Duration::from_secs(10)));
    }
}
