//! Printing over TCP through the C surface: what arrives and what an error says.

mod common;

use std::net::{Ipv4Addr, TcpListener};

use serde_json::Value;
use slipkit::{Document, Encoder, profile};

/// Returns the error kind of a parsed error body.
fn kind(error: &Value) -> &str {
    error["kind"].as_str().expect("the error carries a kind")
}

/// Returns what a print error says may have printed.
fn printed(error: &Value) -> &str {
    error["printed"]
        .as_str()
        .expect("a print error says what may have printed")
}

/// Binds a loopback port, reads its address, and frees it again.
///
/// Another process can take the port between the drop and the connect, so a
/// test that needs a refused connection accepts that the kernel could hand the
/// port away; it fails loudly rather than passing on a different error.
fn freed_port() -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a loopback port binds");
    let address = listener.local_addr().expect("the listener has an address");
    drop(listener);
    address.to_string()
}

#[test]
fn a_printed_job_draws_the_library_preview() {
    for name in ["TM-T88V", "TSP100IV", "generic-80mm"] {
        common::run_emulator(&format!("print-{name}"), name, |address, jobs| {
            let report = common::print_tcp(address, common::fixture(), name, None)
                .expect("the print succeeds");
            let document = Document::from_json(common::fixture()).expect("the fixture parses");
            let profile = profile::find(name).expect("the profile resolves");
            let output = Encoder::new(&profile)
                .encode(&document)
                .expect("the facade encodes the fixture");
            assert_eq!(
                report,
                serde_json::to_vec(&output.report).expect("the report serializes"),
                "{name}: the report is the library's"
            );
            assert_eq!(
                common::next_job(jobs).png,
                Encoder::new(&profile)
                    .preview(&document)
                    .expect("the facade draws the fixture"),
                "{name}: the job is the library's preview"
            );
        });
    }
}

#[test]
fn a_refused_connection_reports_nothing_printed() {
    let address = freed_port();
    let error = common::print_tcp(&address, common::fixture(), "TM-T88V", None)
        .expect_err("a free port refuses the connection");
    assert_eq!(kind(&error), "transport");
    assert_eq!(printed(&error), "nothing");
}

#[test]
fn a_reset_connection_may_have_printed() {
    let (address, peer) = common::resetting_peer();
    let error = common::print_tcp(&address.to_string(), common::fixture(), "TM-T88V", None)
        .expect_err("a reset ends the job as a transport error");
    assert_eq!(kind(&error), "transport");
    assert_eq!(printed(&error), "maybe");
    peer.join().expect("the peer ends");
}

#[test]
fn an_invalid_address_is_a_transport_error() {
    let error = common::print_tcp("127.0.0.1:abc", common::fixture(), "TM-T88V", None)
        .expect_err("the address has no port number");
    assert_eq!(kind(&error), "transport");
    assert_eq!(printed(&error), "nothing");
}

#[test]
fn an_unknown_profile_in_a_print_sends_nothing() {
    let listener =
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("the listener binds a loopback port");
    let address = listener
        .local_addr()
        .expect("the listener has an address")
        .to_string();
    let error = common::print_tcp(&address, common::fixture(), "NoSuch", None)
        .expect_err("the profile is unknown");
    assert_eq!(kind(&error), "unknown_profile");
    assert_eq!(printed(&error), "nothing");
    listener
        .set_nonblocking(true)
        .expect("the listener can go non-blocking");
    let pending = listener.accept();
    assert_eq!(
        pending
            .expect_err("no connection waits at the listener")
            .kind(),
        std::io::ErrorKind::WouldBlock,
        "the call connected before it resolved the profile"
    );
}

#[test]
fn an_address_that_is_not_utf8_is_invalid_input() {
    let error = common::print_tcp_bytes(&[0xFF], common::fixture(), "TM-T88V", None)
        .expect_err("the address is not UTF-8");
    assert_eq!(kind(&error), "invalid_input");
    assert_eq!(printed(&error), "nothing");
}

#[test]
fn the_address_is_checked_last() {
    // A document that does not parse is reported before the address.
    let error = common::print_tcp_bytes(&[0xFF], "{", "TM-T88V", None)
        .expect_err("the document does not parse");
    assert_eq!(kind(&error), "invalid_json");
    assert_eq!(printed(&error), "nothing");

    // A profile that does not resolve is reported before the address.
    let error = common::print_tcp_bytes(&[0xFF], common::fixture(), "NoSuch", None)
        .expect_err("the profile is unknown");
    assert_eq!(kind(&error), "unknown_profile");
    assert_eq!(printed(&error), "nothing");

    // Options that do not parse are reported before the address.
    let error = common::print_tcp_bytes(&[0xFF], common::fixture(), "TM-T88V", Some("{"))
        .expect_err("the options are not JSON");
    assert_eq!(kind(&error), "invalid_json");
    assert_eq!(printed(&error), "nothing");
}

#[test]
fn an_address_error_precedes_an_encode_error() {
    let error = common::print_tcp(
        "127.0.0.1:abc",
        common::fixture(),
        "generic-80mm",
        Some(r#"{"mode":"native"}"#),
    )
    .expect_err("the address is read before the document is encoded");
    assert_eq!(kind(&error), "transport");
    assert_eq!(printed(&error), "nothing");
}

#[test]
fn an_encode_error_sends_nothing() {
    let address = freed_port();
    let error = common::print_tcp(
        &address,
        common::fixture(),
        "generic-80mm",
        Some(r#"{"mode":"native"}"#),
    )
    .expect_err("the image needs drawing");
    assert_eq!(kind(&error), "unsupported");
    assert_eq!(printed(&error), "nothing");
}

#[test]
fn two_prints_on_two_threads_both_arrive() {
    std::thread::scope(|scope| {
        let tm = scope.spawn(|| {
            common::run_emulator("print-thread-tm", "TM-T88V", |address, jobs| {
                let report = common::print_tcp(address, common::fixture(), "TM-T88V", None)
                    .expect("the first print succeeds");
                assert!(!report.is_empty(), "the first print returns a report");
                let document = Document::from_json(common::fixture()).expect("the fixture parses");
                let profile = profile::find("TM-T88V").expect("the profile resolves");
                assert_eq!(
                    common::next_job(jobs).png,
                    Encoder::new(&profile)
                        .preview(&document)
                        .expect("the facade draws the fixture")
                );
            });
        });
        let star = scope.spawn(|| {
            common::run_emulator("print-thread-star", "TSP100IV", |address, jobs| {
                let report = common::print_tcp(address, common::fixture(), "TSP100IV", None)
                    .expect("the second print succeeds");
                assert!(!report.is_empty(), "the second print returns a report");
                let document = Document::from_json(common::fixture()).expect("the fixture parses");
                let profile = profile::find("TSP100IV").expect("the profile resolves");
                assert_eq!(
                    common::next_job(jobs).png,
                    Encoder::new(&profile)
                        .preview(&document)
                        .expect("the facade draws the fixture")
                );
            });
        });
        tm.join().expect("the first thread ends");
        star.join().expect("the second thread ends");
    });
}
