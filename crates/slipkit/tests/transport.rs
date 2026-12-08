//! The `Transport` trait and its errors through the facade.

#![cfg(feature = "transport")]

use std::error::Error as _;
use std::io;
use std::time::Duration;

use slipkit::{Operation, Transport, TransportError};

/// A transport that records a close and keeps the default `read`.
#[derive(Default)]
struct Dummy {
    closed: bool,
}

impl Transport for Dummy {
    fn open(&mut self) -> Result<(), TransportError> {
        Ok(())
    }

    fn write_all(&mut self, _bytes: &[u8]) -> Result<(), TransportError> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), TransportError> {
        Ok(())
    }

    fn finish(&mut self) -> Result<(), TransportError> {
        Ok(())
    }

    fn close(&mut self) {
        self.closed = true;
    }
}

const ADDRESS: &str = "1.2.3.4:9100";

#[test]
fn errors_describe_the_address_and_the_step() {
    let cases = [
        (
            TransportError::Address {
                address: "x".to_owned(),
                reason: "bad".to_owned(),
            },
            "invalid printer address `x`: bad",
        ),
        (
            TransportError::Connect {
                address: ADDRESS.to_owned(),
                source: io::Error::from(io::ErrorKind::ConnectionRefused),
            },
            "cannot connect to 1.2.3.4:9100: connection refused",
        ),
        (
            TransportError::Write {
                address: ADDRESS.to_owned(),
                source: io::Error::from(io::ErrorKind::BrokenPipe),
            },
            "cannot write to 1.2.3.4:9100: broken pipe",
        ),
        (
            TransportError::Read {
                address: ADDRESS.to_owned(),
                source: io::Error::from(io::ErrorKind::ConnectionReset),
            },
            "cannot read from 1.2.3.4:9100: connection reset",
        ),
        (
            TransportError::Finish {
                address: ADDRESS.to_owned(),
                source: io::Error::from(io::ErrorKind::ConnectionReset),
            },
            "cannot finish the job on 1.2.3.4:9100: connection reset",
        ),
        (
            TransportError::Timeout {
                address: ADDRESS.to_owned(),
                operation: Operation::Open,
                after: Some(Duration::from_secs(10)),
            },
            "timed out connecting to 1.2.3.4:9100 after 10s",
        ),
        (
            TransportError::Timeout {
                address: ADDRESS.to_owned(),
                operation: Operation::Write,
                after: Some(Duration::from_secs(30)),
            },
            "timed out writing to 1.2.3.4:9100 after 30s",
        ),
        (
            TransportError::Timeout {
                address: ADDRESS.to_owned(),
                operation: Operation::Read,
                after: None,
            },
            "timed out reading from 1.2.3.4:9100",
        ),
        (
            TransportError::Unsupported {
                operation: Operation::Open,
            },
            "the transport cannot open the device",
        ),
        (
            TransportError::Unsupported {
                operation: Operation::Write,
            },
            "the transport cannot write to the device",
        ),
        (
            TransportError::Unsupported {
                operation: Operation::Read,
            },
            "the transport cannot read from the device",
        ),
    ];

    for (error, expected) in cases {
        assert_eq!(error.to_string(), expected);
    }
}

#[test]
fn io_errors_are_the_source() {
    let with_source = [
        TransportError::Connect {
            address: ADDRESS.to_owned(),
            source: io::Error::from(io::ErrorKind::ConnectionRefused),
        },
        TransportError::Write {
            address: ADDRESS.to_owned(),
            source: io::Error::from(io::ErrorKind::BrokenPipe),
        },
        TransportError::Read {
            address: ADDRESS.to_owned(),
            source: io::Error::from(io::ErrorKind::ConnectionReset),
        },
        TransportError::Finish {
            address: ADDRESS.to_owned(),
            source: io::Error::from(io::ErrorKind::ConnectionReset),
        },
    ];

    for error in with_source {
        assert!(error.source().is_some(), "{error} keeps its I/O error");
    }

    let without_source = [
        TransportError::Address {
            address: "x".to_owned(),
            reason: "bad".to_owned(),
        },
        TransportError::Timeout {
            address: ADDRESS.to_owned(),
            operation: Operation::Write,
            after: Some(Duration::from_secs(30)),
        },
        TransportError::Unsupported {
            operation: Operation::Read,
        },
    ];

    for error in without_source {
        assert!(error.source().is_none(), "{error} has no source");
    }
}

#[test]
fn the_default_read_is_unsupported() {
    let mut dummy = Dummy::default();
    let error = dummy
        .read(&mut [0; 1])
        .expect_err("the default read reports unsupported");
    assert!(
        matches!(
            error,
            TransportError::Unsupported {
                operation: Operation::Read
            }
        ),
        "{error}"
    );
}

#[test]
fn an_address_with_control_characters_is_escaped() {
    let error = TransportError::Address {
        address: "1.2.3.4:9100\x1b[31m".to_owned(),
        reason: "bad".to_owned(),
    };
    let message = error.to_string();
    assert_eq!(
        message,
        "invalid printer address `1.2.3.4:9100\\u{1b}[31m`: bad"
    );
    assert!(
        !message.contains('\x1b'),
        "the line carries no control byte"
    );
}

#[test]
fn the_trait_is_object_safe_and_closes() {
    fn close_through<T: Transport>(mut transport: T) {
        transport.close();
    }

    let mut borrowed = Dummy::default();
    close_through(Box::new(&mut borrowed));
    assert!(
        borrowed.closed,
        "a boxed reference closes the transport it holds"
    );

    let mut object = Dummy::default();
    close_through(Box::new(&mut object) as Box<dyn Transport + '_>);
    assert!(
        object.closed,
        "a boxed trait object closes the transport it holds"
    );

    let mut boxed: Box<dyn Transport> = Box::new(Dummy::default());
    boxed.close();
}

/// A transport whose read succeeds with one byte.
struct Echo;

impl Transport for Echo {
    fn open(&mut self) -> Result<(), TransportError> {
        Ok(())
    }

    fn write_all(&mut self, _bytes: &[u8]) -> Result<(), TransportError> {
        Ok(())
    }

    fn flush(&mut self) -> Result<(), TransportError> {
        Ok(())
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
        match buf.first_mut() {
            Some(first) => {
                *first = b'x';
                Ok(1)
            }
            None => Ok(0),
        }
    }

    fn finish(&mut self) -> Result<(), TransportError> {
        Ok(())
    }

    fn close(&mut self) {}
}

#[test]
fn a_boxed_and_a_borrowed_transport_forward_the_read() {
    fn read_through<T: Transport>(mut transport: T, buf: &mut [u8]) -> usize {
        transport.read(buf).expect("the read forwards")
    }

    let mut buf = [0u8; 1];

    let mut echo = Echo;
    assert_eq!(read_through(&mut echo, &mut buf), 1);
    assert_eq!(buf, [b'x']);

    let boxed: Box<dyn Transport> = Box::new(Echo);
    assert_eq!(read_through(boxed, &mut buf), 1);
    assert_eq!(buf, [b'x']);
}
