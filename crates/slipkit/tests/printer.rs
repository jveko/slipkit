//! The printer through the facade: what it encodes, what it sends, and how it
//! ends a job.
//!
//! The transport is a recorder, so a test sees the calls and the bytes a print
//! makes.

#![cfg(feature = "transport")]

#[cfg(feature = "raster")]
mod common;

use std::error::Error as _;
use std::io;
use std::sync::{Arc, Mutex};

#[cfg(all(feature = "raster", feature = "bundled-font"))]
use slipkit::Options;
#[cfg(feature = "raster")]
use slipkit::Report;
use slipkit::profile::Protocol;
use slipkit::{
    Document, Encoder, PrintError, Printer, Profile, RenderMode, Transport, TransportError,
};

const ADDRESS: &str = "127.0.0.1:9100";

/// The calls a transport received, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Open,
    Write,
    Flush,
    Finish,
    Close,
}

/// A transport that records its calls and the bytes it accepted.
#[derive(Clone, Default)]
struct Recording {
    calls: Arc<Mutex<Vec<Call>>>,
    bytes: Arc<Mutex<Vec<u8>>>,
    fail_open: bool,
    fail_write: bool,
}

impl Recording {
    fn calls(&self) -> Vec<Call> {
        self.calls
            .lock()
            .expect("the recording mutex is not poisoned")
            .clone()
    }

    fn bytes(&self) -> Vec<u8> {
        self.bytes
            .lock()
            .expect("the recording mutex is not poisoned")
            .clone()
    }

    fn record(&self, call: Call) {
        self.calls
            .lock()
            .expect("the recording mutex is not poisoned")
            .push(call);
    }
}

impl Transport for Recording {
    fn open(&mut self) -> Result<(), TransportError> {
        self.record(Call::Open);
        if self.fail_open {
            return Err(TransportError::Connect {
                address: ADDRESS.to_owned(),
                source: io::Error::from(io::ErrorKind::ConnectionRefused),
            });
        }
        Ok(())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), TransportError> {
        self.record(Call::Write);
        if self.fail_write {
            return Err(TransportError::Write {
                address: ADDRESS.to_owned(),
                source: io::Error::from(io::ErrorKind::BrokenPipe),
            });
        }
        self.bytes
            .lock()
            .expect("the recording mutex is not poisoned")
            .extend_from_slice(bytes);
        Ok(())
    }

    fn flush(&mut self) -> Result<(), TransportError> {
        self.record(Call::Flush);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), TransportError> {
        self.record(Call::Finish);
        Ok(())
    }

    fn close(&mut self) {
        self.record(Call::Close);
    }
}

fn profile() -> Profile {
    slipkit::profile::generic(576, Protocol::EscPos).expect("the generic profile builds")
}

fn document(json: &str) -> Document {
    Document::from_json(json).expect("the test document is valid")
}

#[test]
fn a_print_sends_the_encoder_bytes_and_returns_its_report() {
    let profile = profile();
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
        {"type":"text","content":"Hello"},
        {"type":"raw","escpos":"AAECAw=="}]}}"#,
    );
    let output = Encoder::new(&profile)
        .encode(&document)
        .expect("the document prints natively");
    assert_eq!(
        output.report.raw_commands.len(),
        1,
        "the report has an entry to compare"
    );

    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile, rec);
    let report = printer.print(&document).expect("the print succeeds");

    assert_eq!(seen.bytes(), output.bytes);
    assert_eq!(report, output.report);
}

#[test]
fn a_print_opens_one_connection_and_closes_it() {
    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile(), rec);
    printer
        .print(&document(
            r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
        ))
        .expect("the print succeeds");

    assert_eq!(
        seen.calls(),
        [
            Call::Open,
            Call::Write,
            Call::Flush,
            Call::Finish,
            Call::Close
        ]
    );
}

#[test]
fn an_encode_error_does_not_open_a_connection() {
    let profile = profile();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"漢字"}}"#);
    let expected = Encoder::new(&profile)
        .mode(RenderMode::Native)
        .encode(&document)
        .expect_err("the profile cannot print CJK natively");

    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile, rec).mode(RenderMode::Native);
    let error = printer
        .print(&document)
        .expect_err("the document cannot print natively");

    assert!(matches!(error, PrintError::Encode(_)));
    assert_eq!(error.to_string(), expected.to_string());
    assert!(
        error.source().is_none(),
        "the wrapper names the encoding error once and adds no source of its own"
    );
    assert!(seen.calls().is_empty());
}

#[test]
fn a_transport_error_is_the_source() {
    let rec = Recording {
        fail_write: true,
        ..Recording::default()
    };
    let mut printer = Printer::new(profile(), rec);
    let error = printer
        .print(&document(
            r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
        ))
        .expect_err("the write fails");

    let PrintError::Transport(transport) = &error else {
        panic!("a failed write is a transport error, got {error:?}");
    };
    assert!(matches!(transport, TransportError::Write { .. }));
    let source = error
        .source()
        .expect("the write error below the printer is the source");
    assert_eq!(source.to_string(), "broken pipe");
    assert_eq!(error.to_string(), transport.to_string());
}

#[test]
fn a_chain_walks_past_the_transport_error() {
    let error = PrintError::Transport(TransportError::Connect {
        address: ADDRESS.to_owned(),
        source: io::Error::from(io::ErrorKind::ConnectionRefused),
    });
    let top = error.to_string();
    assert_eq!(top, "cannot connect to 127.0.0.1:9100: connection refused");

    let mut chain = Vec::new();
    let mut current: Option<&(dyn std::error::Error + 'static)> = Some(&error);
    while let Some(error) = current {
        chain.push(error.to_string());
        current = error.source();
    }

    assert_eq!(
        chain.iter().filter(|message| **message == top).count(),
        1,
        "the top message appears once: {chain:?}"
    );
    assert!(
        chain.iter().any(|message| message == "connection refused"),
        "the chain holds the I/O error: {chain:?}"
    );
}

#[test]
fn a_borrowed_transport_prints() {
    let mut rec = Recording::default();
    let mut printer = Printer::new(profile(), &mut rec);
    printer
        .print(&document(
            r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
        ))
        .expect("the print succeeds");
    drop(printer);

    assert!(!rec.bytes().is_empty(), "the print sent its bytes");
    assert_eq!(
        rec.calls(),
        [
            Call::Open,
            Call::Write,
            Call::Flush,
            Call::Finish,
            Call::Close
        ]
    );
}

#[test]
fn a_write_error_still_closes_the_connection() {
    let rec = Recording {
        fail_write: true,
        ..Recording::default()
    };
    let seen = rec.clone();
    let mut printer = Printer::new(profile(), rec);
    printer
        .print(&document(
            r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
        ))
        .expect_err("the write fails");

    assert_eq!(seen.calls(), [Call::Open, Call::Write, Call::Close]);
}

#[test]
fn an_open_error_does_not_write_or_close() {
    let rec = Recording {
        fail_open: true,
        ..Recording::default()
    };
    let seen = rec.clone();
    let mut printer = Printer::new(profile(), rec);
    let error = printer
        .print(&document(
            r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
        ))
        .expect_err("the open fails");

    assert!(matches!(
        error,
        PrintError::Transport(TransportError::Connect { .. })
    ));
    assert_eq!(seen.calls(), [Call::Open]);
}

#[test]
fn a_boxed_transport_prints() {
    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile(), Box::new(rec) as Box<dyn Transport>);
    printer
        .print(&document(
            r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
        ))
        .expect("the print succeeds");

    assert!(!seen.bytes().is_empty());
    assert_eq!(
        seen.calls(),
        [
            Call::Open,
            Call::Write,
            Call::Flush,
            Call::Finish,
            Call::Close
        ]
    );
}

#[cfg(all(feature = "raster", feature = "bundled-font"))]
#[test]
fn options_and_mode_reach_the_encoder() {
    let profile = profile();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#);
    let options = Options::from_json(r#"{"mode":"raster"}"#).expect("the options parse");
    let expected = Encoder::new(&profile)
        .options(options.clone())
        .encode(&document)
        .expect("the document draws");
    let automatic = Encoder::new(&profile)
        .encode(&document)
        .expect("the document prints natively");
    assert_ne!(expected.bytes, automatic.bytes);

    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile, rec).options(options);
    printer.print(&document).expect("the print succeeds");

    assert_eq!(seen.bytes(), expected.bytes);
}

#[test]
fn print_raw_sends_bytes_unchanged() {
    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile(), rec);
    printer.print_raw(b"\x1b@hi").expect("the raw job sends");

    assert_eq!(seen.bytes(), b"\x1b@hi");
    assert_eq!(seen.calls().last(), Some(&Call::Close));
}

#[test]
fn a_raw_write_error_is_returned() {
    let rec = Recording {
        fail_write: true,
        ..Recording::default()
    };
    let seen = rec.clone();
    let mut printer = Printer::new(profile(), rec);
    let error = printer.print_raw(b"job").expect_err("the write fails");

    assert!(matches!(
        error,
        PrintError::Transport(TransportError::Write { .. })
    ));
    assert_eq!(seen.calls(), [Call::Open, Call::Write, Call::Close]);
}

#[cfg(feature = "raster")]
#[test]
fn a_painter_reaches_the_encoder() {
    let profile = profile();
    let painter =
        slipkit::Painter::with_font_data(common::naskh_data()).expect("the Naskh subset parses");
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"مرحبا"}}"#);
    let expected = Encoder::new(&profile)
        .painter(&painter)
        .encode(&document)
        .expect("the painter draws the text");
    let Report { raster_bands, .. } = expected.report.clone();
    assert_eq!(raster_bands.len(), 1);

    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile, rec).painter(&painter);
    let report = printer.print(&document).expect("the print succeeds");

    assert_eq!(report.raster_bands.len(), 1);
    assert_eq!(seen.bytes(), expected.bytes);
}

#[cfg(all(feature = "raster", feature = "bundled-font"))]
#[test]
fn options_survive_the_painter() {
    let profile = profile();
    let painter = slipkit::Painter::new().expect("the bundled font loads");
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#);
    let options = Options::from_json(r#"{"mode":"raster"}"#).expect("the options parse");
    let expected = Encoder::new(&profile)
        .options(options.clone())
        .painter(&painter)
        .encode(&document)
        .expect("the document draws");
    let native = Encoder::new(&profile)
        .painter(&painter)
        .encode(&document)
        .expect("the document prints natively");
    assert_ne!(expected.bytes, native.bytes);

    let rec = Recording::default();
    let seen = rec.clone();
    let mut printer = Printer::new(profile, rec)
        .options(options)
        .painter(&painter);
    printer.print(&document).expect("the print succeeds");

    assert_eq!(seen.bytes(), expected.bytes);
}
