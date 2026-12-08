//! Transports that carry a printing job to a device.
//!
//! A [`Transport`] moves the bytes of one job to a printer. A caller drives it
//! through [`open`](Transport::open), [`write_all`](Transport::write_all),
//! [`flush`](Transport::flush), [`finish`](Transport::finish) and
//! [`close`](Transport::close), in that order, for one job. A transport that
//! also reads, such as a network socket, implements
//! [`read`](Transport::read) for the status replies a device sends back.
//!
//! [`TransportError`] names the device address and the step that failed, so
//! a caller can say what reached the printer and whether a retry is safe.

use std::error::Error;
use std::fmt;
use std::time::Duration;

/// A step of a job that a transport performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Operation {
    /// Connecting to the device.
    Open,
    /// Sending job bytes to the device.
    Write,
    /// Reading bytes the device sends back.
    Read,
}

impl Operation {
    /// How the operation reads in a timeout message.
    fn progress(self) -> &'static str {
        match self {
            Self::Open => "connecting to",
            Self::Write => "writing to",
            Self::Read => "reading from",
        }
    }

    /// How the operation reads in an unsupported message.
    fn action(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Write => "write to",
            Self::Read => "read from",
        }
    }
}

/// A step of a printing job that a transport could not complete.
///
/// An error names the device address and, for an I/O error, keeps the
/// [`std::io::Error`] as its [`source`](Error::source). An
/// [`Address`](TransportError::Address) shows the input address with control
/// characters escaped, so a logged line cannot carry terminal control bytes.
///
/// What a caller can conclude from an error, and whether a retry is safe:
///
/// | Error | What reached the printer | A blind retry |
/// |---|---|---|
/// | `Address`, `Connect`, an `Open` timeout | nothing | safe |
/// | `Write`, a `Write` timeout | part of the job at most | can print a partial receipt and duplicate it |
/// | `Finish` | the whole job | the device did not end the session cleanly, so the receipt may or may not have printed; a retry can duplicate it |
/// | `Read` | nothing of the job, because a print does not read | not applicable to a print |
#[derive(Debug)]
#[non_exhaustive]
pub enum TransportError {
    /// The device address cannot be read.
    Address {
        /// The address as the caller gave it.
        address: String,
        /// What is wrong with the address.
        reason: String,
    },
    /// The device could not be reached.
    Connect {
        /// The device address in canonical form.
        address: String,
        /// Why the connection failed.
        source: std::io::Error,
    },
    /// Part of the job could not be written.
    ///
    /// The bytes before the failure may have reached the device, so a retry
    /// can print a partial receipt.
    Write {
        /// The device address in canonical form.
        address: String,
        /// Why the write failed.
        source: std::io::Error,
    },
    /// Bytes the device sends back could not be read.
    Read {
        /// The device address in canonical form.
        address: String,
        /// Why the read failed.
        source: std::io::Error,
    },
    /// The whole job was sent, but the device did not end the session cleanly.
    ///
    /// The receipt may or may not have printed, so a caller that retries on
    /// every error can print it twice. Report the failure rather than retry.
    Finish {
        /// The device address in canonical form.
        address: String,
        /// Why the session did not end cleanly.
        source: std::io::Error,
    },
    /// A step took longer than its limit.
    ///
    /// A timeout during a drain as a job ends is not an error, so this variant
    /// describes only a connect, write or read that gave up.
    Timeout {
        /// The device address in canonical form.
        address: String,
        /// The step that ran out of time.
        operation: Operation,
        /// The configured limit, or [`None`] when no limit is set and the
        /// operating system limit applied.
        after: Option<Duration>,
    },
    /// The transport does not implement the operation.
    Unsupported {
        /// The step the transport cannot perform.
        operation: Operation,
    },
}

impl fmt::Display for TransportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Address { address, reason } => {
                write!(
                    f,
                    "invalid printer address `{}`: {reason}",
                    address.escape_debug()
                )
            }
            Self::Connect { address, source } => {
                write!(f, "cannot connect to {address}: {source}")
            }
            Self::Write { address, source } => write!(f, "cannot write to {address}: {source}"),
            Self::Read { address, source } => write!(f, "cannot read from {address}: {source}"),
            Self::Finish { address, source } => {
                write!(f, "cannot finish the job on {address}: {source}")
            }
            Self::Timeout {
                address,
                operation,
                after,
            } => {
                let step = operation.progress();
                match after {
                    Some(after) => write!(f, "timed out {step} {address} after {after:?}"),
                    None => write!(f, "timed out {step} {address}"),
                }
            }
            Self::Unsupported { operation } => {
                write!(f, "the transport cannot {} the device", operation.action())
            }
        }
    }
}

impl Error for TransportError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Connect { source, .. }
            | Self::Write { source, .. }
            | Self::Read { source, .. }
            | Self::Finish { source, .. } => Some(source),
            Self::Address { .. } | Self::Timeout { .. } | Self::Unsupported { .. } => None,
        }
    }
}

/// A connection that carries the bytes of one printing job to a device.
///
/// A caller drives a transport through [`open`](Transport::open),
/// [`write_all`](Transport::write_all), [`flush`](Transport::flush),
/// [`finish`](Transport::finish) and [`close`](Transport::close), in that
/// order, for one job. One job uses one connection.
///
/// If `open` fails, the caller does not call `close`, so a transport that took
/// resources before the failure releases them itself. Once `open` succeeds,
/// the caller calls `close` after the job, including after an error from
/// `write_all`, `flush` or `finish`.
///
/// The trait is object safe and places no `Send` bound on a transport, so a
/// caller can hold a `Box<dyn Transport>`. It is implemented for `Box<T>` and
/// `&mut T` where `T: Transport + ?Sized`, and every method forwards to the
/// inner transport.
pub trait Transport {
    /// Opens a connection to the device.
    ///
    /// A caller opens one connection per job and does not reuse it. This is
    /// the only step that resolves an address and dials.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError::Address`] when the stored address cannot be
    /// read, a [`TransportError::Connect`] when the device cannot be reached,
    /// and a [`TransportError::Timeout`] for [`Operation::Open`] when the
    /// configured connect limit runs out.
    fn open(&mut self) -> Result<(), TransportError>;

    /// Writes all of `bytes` to the device.
    ///
    /// The bytes are one part of the job and are sent in order.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError::Write`] when the device closes the
    /// connection, and a [`TransportError::Timeout`] for [`Operation::Write`]
    /// when the configured write limit runs out. Part of the job may have
    /// reached the device.
    fn write_all(&mut self, bytes: &[u8]) -> Result<(), TransportError>;

    /// Sends the job bytes the transport holds in a buffer.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError::Write`] or a write
    /// [`TransportError::Timeout`] when the buffered bytes cannot be sent.
    fn flush(&mut self) -> Result<(), TransportError>;

    /// Reads bytes the device sends back into `buf`.
    ///
    /// Returns the number of bytes read, or 0 at the end of the stream. A
    /// caller repeats the call until it holds the reply it expects or reads 0.
    /// A job does not use this step. A future status feature reads the
    /// printer's replies here, such as the bytes a printer sends when a
    /// connection opens.
    ///
    /// The default reports [`Operation::Read`] as unsupported, so a
    /// write-only transport implements five methods.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError::Unsupported`] from the default, and a
    /// [`TransportError::Read`] or a read [`TransportError::Timeout`] from a
    /// transport that reads.
    fn read(&mut self, _buf: &mut [u8]) -> Result<usize, TransportError> {
        Err(TransportError::Unsupported {
            operation: Operation::Read,
        })
    }

    /// Ends the job and waits a bounded time for the device to acknowledge it.
    ///
    /// The transport flushes, closes the write side of the connection so the
    /// device sees the end of the job, and reads and discards what the device
    /// sends back until it closes the session. The connection stays usable for
    /// [`read`](Transport::read) until [`close`](Transport::close).
    ///
    /// A device that keeps the session open makes this step wait for the read
    /// limit and then return `Ok`. A drain timeout is not an error, because
    /// the job was written.
    ///
    /// # Errors
    ///
    /// Returns a [`TransportError::Finish`] when the session does not end
    /// cleanly, such as a device that resets the connection or a write side
    /// that cannot be closed. The whole job was sent, but the device did not
    /// end the session, so the receipt may or may not have printed and a
    /// blind retry can duplicate it.
    fn finish(&mut self) -> Result<(), TransportError>;

    /// Releases the connection.
    ///
    /// The caller calls this once after a job whose `open` succeeded,
    /// including after an error. Closing reports nothing, because a connection
    /// that is already gone is not a failure.
    ///
    /// This method is required, not defaulted, so that every transport
    /// releases the connection it holds.
    fn close(&mut self);
}

impl<T: Transport + ?Sized> Transport for Box<T> {
    fn open(&mut self) -> Result<(), TransportError> {
        (**self).open()
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), TransportError> {
        (**self).write_all(bytes)
    }

    fn flush(&mut self) -> Result<(), TransportError> {
        (**self).flush()
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
        (**self).read(buf)
    }

    fn finish(&mut self) -> Result<(), TransportError> {
        (**self).finish()
    }

    fn close(&mut self) {
        (**self).close();
    }
}

impl<T: Transport + ?Sized> Transport for &mut T {
    fn open(&mut self) -> Result<(), TransportError> {
        (**self).open()
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), TransportError> {
        (**self).write_all(bytes)
    }

    fn flush(&mut self) -> Result<(), TransportError> {
        (**self).flush()
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
        (**self).read(buf)
    }

    fn finish(&mut self) -> Result<(), TransportError> {
        (**self).finish()
    }

    fn close(&mut self) {
        (**self).close();
    }
}
