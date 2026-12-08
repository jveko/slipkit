//! The TCP transport over real sockets.
//!
//! Every test binds an ephemeral loopback port and drives both ends: the
//! client through [`TcpTransport`], and a peer thread that plays the printer
//! and asserts what it received. The tests wait on channels with a bound
//! instead of sleeping, and join their peer threads.

#![cfg(feature = "tcp")]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use slipkit::profile::{Protocol, generic};
use slipkit::{Operation, PrintError, Printer, TcpTransport, Transport, TransportError};

const WAIT: Duration = Duration::from_secs(10);

fn peer() -> (TcpListener, SocketAddr) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    (listener, addr)
}

fn profile() -> slipkit::Profile {
    generic(576, Protocol::EscPos).unwrap()
}

#[test]
fn addresses_get_a_default_port_and_a_canonical_form() {
    for (input, expected) in [
        ("192.168.1.50", "192.168.1.50:9100"),
        ("192.168.1.50:9101", "192.168.1.50:9101"),
        ("printer.local", "printer.local:9100"),
        ("printer.local:9101", "printer.local:9101"),
        ("[2001:db8::1]", "[2001:db8::1]:9100"),
        ("[2001:db8::1]:9101", "[2001:db8::1]:9101"),
        ("[192.168.1.50]:9101", "192.168.1.50:9101"),
        ("2001:db8::1", "[2001:db8::1]:9100"),
        ("::1:9100", "[::1:9100]:9100"),
    ] {
        assert_eq!(
            TcpTransport::new(input).unwrap().address(),
            expected,
            "{input}"
        );
    }
}

#[test]
fn address_forms_that_cannot_be_read_are_rejected() {
    for input in [
        "",
        ":9100",
        "192.168.1.50:",
        "192.168.1.50:0",
        "192.168.1.50:70000",
        "192.168.1.50:abc",
        "host:+9100",
        "host:9100:extra",
        "a:b:9100",
        "host name",
        "host name:9100",
        "1.2.3",
        "127.1",
        "1.2.3.4.5",
        "[::1",
        "[::1]x",
        "[not-an-ip]:9100",
        "[fe80::1%2]",
    ] {
        match TcpTransport::new(input) {
            Err(TransportError::Address { address, .. }) => assert_eq!(address, input),
            other => panic!("{input} must be rejected, got {other:?}"),
        }
    }
}

#[test]
fn a_refused_connection_names_the_address() {
    let addr = {
        let (listener, addr) = peer();
        drop(listener);
        addr
    };
    let mut transport = TcpTransport::new(&addr.to_string()).unwrap();
    match transport.open() {
        Err(TransportError::Connect { address, source }) => {
            assert_eq!(address, addr.to_string());
            assert_eq!(source.kind(), std::io::ErrorKind::ConnectionRefused);
        }
        other => panic!("expected a refused connection, got {other:?}"),
    }
}

#[test]
fn a_connect_timeout_is_bounded_and_names_the_address() {
    let mut transport = TcpTransport::new("192.0.2.1:9100")
        .unwrap()
        .connect_timeout(Duration::from_millis(200));
    let started = Instant::now();
    let error = transport.open().unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(2));
    match error {
        TransportError::Connect { address, .. } => assert_eq!(address, "192.0.2.1:9100"),
        TransportError::Timeout {
            address,
            operation: Operation::Open,
            after,
        } => {
            assert_eq!(address, "192.0.2.1:9100");
            assert_eq!(after, Some(Duration::from_millis(200)));
        }
        other => panic!("expected a connect error or an open timeout, got {other:?}"),
    }
}

#[test]
fn a_peer_that_closes_mid_job_fails_the_job() {
    let (listener, addr) = peer();
    let peer_thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut one = [0u8; 1];
        stream.read_exact(&mut one).unwrap();
        drop(stream);
    });
    let mut printer = Printer::new(profile(), TcpTransport::new(&addr.to_string()).unwrap());
    let job = vec![0u8; 8 << 20];
    let error = printer.print_raw(&job).unwrap_err();
    match &error {
        PrintError::Transport(TransportError::Write { address, .. })
        | PrintError::Transport(TransportError::Finish { address, .. }) => {
            assert_eq!(address, &addr.to_string());
        }
        other => panic!("expected a write or finish error, got {other:?}"),
    }
    peer_thread.join().unwrap();
}

#[test]
fn a_peer_that_never_reads_fails_the_write_after_the_timeout() {
    let (listener, addr) = peer();
    let (stop, stopped) = mpsc::channel::<()>();
    let peer_thread = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let _ = stopped.recv_timeout(WAIT);
        drop(stream);
    });
    let mut printer = Printer::new(
        profile(),
        TcpTransport::new(&addr.to_string())
            .unwrap()
            .write_timeout(Duration::from_millis(200)),
    );
    let job = vec![0u8; 32 << 20];
    let started = Instant::now();
    let error = printer.print_raw(&job).unwrap_err();
    assert!(started.elapsed() < Duration::from_secs(10));
    match error {
        PrintError::Transport(TransportError::Timeout {
            address,
            operation: Operation::Write,
            after: Some(after),
        }) => {
            assert_eq!(address, addr.to_string());
            assert_eq!(after, Duration::from_millis(200));
        }
        other => panic!("expected a write timeout, got {other:?}"),
    }
    stop.send(()).unwrap();
    peer_thread.join().unwrap();
}

#[test]
fn status_bytes_sent_on_accept_are_drained() {
    let (listener, addr) = peer();
    let (status_sent, status) = mpsc::channel::<()>();
    let (eof, eof_seen) = mpsc::channel::<()>();
    let (closed, closed_seen) = mpsc::channel::<()>();
    let peer_thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        stream.write_all(&[0x12; 8]).unwrap();
        status_sent.send(()).unwrap();
        let mut job = Vec::new();
        stream.read_to_end(&mut job).unwrap();
        assert_eq!(job, b"job");
        eof.send(()).unwrap();
        let _ = closed_seen.recv_timeout(WAIT);
        assert!(
            stream.take_error().unwrap().is_none(),
            "the peer socket saw an error, which means the client closed with unread bytes"
        );
    });
    let mut transport = TcpTransport::new(&addr.to_string())
        .unwrap()
        .read_timeout(Duration::from_millis(200));
    transport.open().unwrap();
    status.recv_timeout(WAIT).unwrap();
    transport.write_all(b"job").unwrap();
    transport.flush().unwrap();
    transport.finish().unwrap();
    transport.close();
    closed.send(()).unwrap();
    eof_seen.recv_timeout(WAIT).unwrap();
    peer_thread.join().unwrap();
}

#[test]
fn a_reset_during_the_drain_is_a_finish_error() {
    let (listener, addr) = peer();
    let (read_job, job_read) = mpsc::channel::<()>();
    let peer_thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut one = [0u8; 1];
        stream.read_exact(&mut one).unwrap();
        read_job.send(()).unwrap();
        drop(stream);
    });
    let mut transport = TcpTransport::new(&addr.to_string())
        .unwrap()
        .read_timeout(Duration::from_millis(200));
    transport.open().unwrap();
    transport.write_all(b"job").unwrap();
    transport.flush().unwrap();
    job_read.recv_timeout(WAIT).unwrap();
    match transport.finish() {
        Err(TransportError::Finish { address, .. }) => assert_eq!(address, addr.to_string()),
        other => panic!("expected a finish error, got {other:?}"),
    }
    transport.close();
    peer_thread.join().unwrap();
}

#[test]
fn the_drain_ends_at_one_deadline() {
    let (listener, addr) = peer();
    let (stop, stopped) = mpsc::channel::<()>();
    let peer_thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        for _ in 0..30 {
            if stream.write_all(&[0x12]).is_err() {
                break;
            }
            if stopped.recv_timeout(Duration::from_millis(100)).is_ok() {
                break;
            }
        }
    });
    let mut transport = TcpTransport::new(&addr.to_string())
        .unwrap()
        .read_timeout(Duration::from_millis(200));
    transport.open().unwrap();
    transport.write_all(b"job").unwrap();
    transport.flush().unwrap();
    let started = Instant::now();
    transport.finish().unwrap();
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    transport.close();
    stop.send(()).unwrap();
    peer_thread.join().unwrap();
}

#[test]
fn finishing_returns_quickly_when_the_printer_closes() {
    let (listener, addr) = peer();
    let peer_thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut job = Vec::new();
        stream.read_to_end(&mut job).unwrap();
        assert_eq!(job, b"job");
    });
    let mut printer = Printer::new(
        profile(),
        TcpTransport::new(&addr.to_string())
            .unwrap()
            .read_timeout(Duration::from_secs(2)),
    );
    let started = Instant::now();
    printer.print_raw(b"job").unwrap();
    let elapsed = started.elapsed();
    assert!(elapsed < Duration::from_secs(1), "{elapsed:?}");
    peer_thread.join().unwrap();
}

#[test]
fn finishing_waits_for_a_printer_that_holds_the_session() {
    let (listener, addr) = peer();
    let (stop, stopped) = mpsc::channel::<()>();
    let peer_thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(WAIT)).unwrap();
        let mut job = Vec::new();
        stream.read_to_end(&mut job).unwrap();
        assert_eq!(job, b"job");
        let _ = stopped.recv_timeout(WAIT);
    });
    let mut printer = Printer::new(
        profile(),
        TcpTransport::new(&addr.to_string())
            .unwrap()
            .read_timeout(Duration::from_millis(200)),
    );
    let started = Instant::now();
    printer.print_raw(b"job").unwrap();
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(100), "{elapsed:?}");
    assert!(elapsed < Duration::from_secs(2), "{elapsed:?}");
    stop.send(()).unwrap();
    peer_thread.join().unwrap();
}

#[test]
fn read_returns_the_bytes_the_peer_sends() {
    let (listener, addr) = peer();
    let peer_thread = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.write_all(&[0x12, 0x00]).unwrap();
    });
    let mut transport = TcpTransport::new(&addr.to_string())
        .unwrap()
        .read_timeout(Duration::from_secs(2));
    transport.open().unwrap();
    let mut got = Vec::new();
    let mut buf = [0u8; 2];
    let deadline = Instant::now() + WAIT;
    while got.len() < 2 && Instant::now() < deadline {
        let read = transport.read(&mut buf).unwrap();
        if read == 0 {
            break;
        }
        got.extend_from_slice(&buf[..read]);
    }
    assert_eq!(got, [0x12, 0x00]);
    transport.close();
    peer_thread.join().unwrap();
}

#[test]
fn read_times_out_after_the_read_timeout() {
    let (listener, addr) = peer();
    let (stop, stopped) = mpsc::channel::<()>();
    let peer_thread = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let _ = stopped.recv_timeout(WAIT);
        drop(stream);
    });
    let mut transport = TcpTransport::new(&addr.to_string())
        .unwrap()
        .read_timeout(Duration::from_millis(200));
    transport.open().unwrap();
    let started = Instant::now();
    let mut buf = [0u8; 1];
    match transport.read(&mut buf) {
        Err(TransportError::Timeout {
            operation: Operation::Read,
            after: Some(after),
            ..
        }) => assert_eq!(after, Duration::from_millis(200)),
        other => panic!("expected a read timeout, got {other:?}"),
    }
    assert!(started.elapsed() >= Duration::from_millis(100));
    transport.close();
    stop.send(()).unwrap();
    peer_thread.join().unwrap();
}

#[test]
fn a_peer_that_closed_at_once_makes_finish_report_not_connected() {
    let (listener, addr) = peer();
    let peer_thread = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        drop(stream);
    });
    let mut transport = TcpTransport::new(&addr.to_string()).unwrap();
    transport.open().unwrap();
    peer_thread.join().unwrap();
    transport
        .write_all(b"job")
        .expect("the first write is buffered after the early close");
    transport.flush().unwrap();
    match transport.finish() {
        Err(TransportError::Finish { address, source }) => {
            assert_eq!(address, addr.to_string());
            assert_eq!(source.kind(), std::io::ErrorKind::NotConnected);
        }
        other => panic!("expected a not-connected finish error, got {other:?}"),
    }
    transport.close();
}

#[cfg(not(feature = "raster"))]
#[test]
fn a_printer_without_raster_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<Printer<'static, TcpTransport>>();
}

/// A smoke test for name resolution: it depends on the hosts file resolving
/// `localhost` to both loopback addresses, so the refused one falls through.
#[test]
fn a_name_with_several_addresses_uses_one_that_accepts() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let mut transport = TcpTransport::new(&format!("localhost:{port}")).unwrap();
    transport
        .open()
        .expect("localhost reaches the IPv4 listener");
    transport.close();
}
