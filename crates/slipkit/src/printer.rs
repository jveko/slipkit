//! A printer that encodes a document and sends it through a transport.
//!
//! [`Printer`] holds a [`Profile`], the [`Options`] to encode with, and a
//! [`Transport`]. [`Printer::print`] encodes a document and sends the bytes as
//! one job, and [`Printer::print_raw`] sends bytes the caller encoded. One
//! job uses one connection.
//!
//! A job ends by flushing the bytes, closing the write side of the connection
//! so the device sees the end of the job, and reading and discarding what the
//! device sends back until it closes the session. Closing the write side sends
//! a FIN, the end-of-stream mark of a TCP connection. The reading is the
//! drain: the bytes the device sends are read so that the close does not reset
//! the connection. A reset is the connection torn down without that close, and
//! some printers discard print data when it arrives.

use std::error::Error as StdError;
use std::fmt;
use std::marker::PhantomData;

use slipkit_core::{Document, Error, Options, Profile, RenderMode, Report};

#[cfg(feature = "raster")]
use crate::Painter;
use crate::transport::{Transport, TransportError};
use crate::{Encoder, Output};

/// Why a print job did not finish.
///
/// [`Printer::print`] and [`Printer::print_raw`] return this. The error
/// forwards its message to the error that caused it, and its
/// [`source`](StdError::source) is the error below that one, so a caller that
/// walks the chain prints each message once and can still match the variant it
/// needs.
///
/// A [`Transport`](PrintError::Transport) error that is a
/// [`Finish`](TransportError::Finish) means the whole job was sent but the
/// device did not end the session cleanly. The receipt may or may not have
/// printed, so a caller that retries on every error can print it twice.
#[derive(Debug)]
#[non_exhaustive]
pub enum PrintError {
    /// The document cannot be encoded for the profile.
    Encode(Error),
    /// The transport could not carry the job to the device.
    Transport(TransportError),
}

impl fmt::Display for PrintError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Encode(error) => error.fmt(f),
            Self::Transport(error) => error.fmt(f),
        }
    }
}

impl StdError for PrintError {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match self {
            Self::Encode(error) => error.source(),
            Self::Transport(error) => error.source(),
        }
    }
}

impl From<Error> for PrintError {
    fn from(error: Error) -> Self {
        Self::Encode(error)
    }
}

impl From<TransportError> for PrintError {
    fn from(error: TransportError) -> Self {
        Self::Transport(error)
    }
}

/// Prints documents and raw bytes through a transport.
///
/// A printer holds a [`Profile`], the [`Options`] to encode with, and a
/// [`Transport`]. [`print`](Printer::print) encodes a document and sends the
/// bytes as one job, and [`print_raw`](Printer::print_raw) sends bytes the
/// caller already encoded. A document is encoded before a connection opens, so
/// a document that cannot be encoded sends nothing.
///
/// One job uses one connection: the transport opens it, receives the bytes,
/// flushes them, ends the job and closes it. A printer can print several
/// documents, and each print opens the connection again.
///
/// # Send
///
/// Without the `raster` feature a printer is [`Send`] when its transport is,
/// so a caller can build it on one thread and print on another. With `raster`
/// it borrows a `Painter`, and a painter is not [`Sync`], so the printer is
/// not [`Send`]: build it and print on the thread that prints.
#[derive(Debug)]
pub struct Printer<'a, T: Transport> {
    profile: Profile,
    options: Options,
    transport: T,
    #[cfg(feature = "raster")]
    painter: Option<&'a Painter>,
    marker: PhantomData<&'a ()>,
}

impl<'a, T: Transport> Printer<'a, T> {
    /// Creates a printer for `profile` that sends through `transport`.
    ///
    /// The printer starts with the default [`Options`], which select
    /// [`RenderMode::Auto`], and with no caller painter. Without a painter the
    /// bundled font draws the bands the profile cannot print natively.
    pub fn new(profile: Profile, transport: T) -> Self {
        Self {
            profile,
            options: Options::default(),
            transport,
            #[cfg(feature = "raster")]
            painter: None,
            marker: PhantomData,
        }
    }

    /// Uses `options` instead of the defaults.
    #[must_use]
    pub fn options(mut self, options: Options) -> Self {
        self.options = options;
        self
    }

    /// Sets the render mode and keeps the other options.
    ///
    /// This sets [`Options::mode`] on the options the printer holds.
    #[must_use]
    pub fn mode(mut self, mode: RenderMode) -> Self {
        self.options.mode = mode;
        self
    }

    /// Draws with `painter` instead of the bundled font.
    ///
    /// The painter measures shaped text and draws every band the native
    /// command set cannot reproduce, so it decides which characters the output
    /// can hold.
    #[cfg(feature = "raster")]
    #[must_use]
    pub fn painter<'b>(self, painter: &'b Painter) -> Printer<'b, T> {
        Printer {
            profile: self.profile,
            options: self.options,
            transport: self.transport,
            painter: Some(painter),
            marker: PhantomData,
        }
    }

    /// Encodes a document, sends the bytes as one job and returns the report.
    ///
    /// The document is encoded with this printer's profile, options and
    /// painter, exactly as [`Encoder::encode`] does, and before the connection
    /// opens. A document that cannot be encoded returns
    /// [`PrintError::Encode`] and nothing is sent.
    ///
    /// The job uses one connection. The transport opens it, receives the
    /// bytes, flushes them, ends the job and closes the connection, in that
    /// order, including after a failed write, flush or finish. One printer
    /// runs one job at a time.
    ///
    /// The transport ends the job by flushing, closing the write side of the
    /// connection and draining what the device sends back. Closing the write
    /// side sends a FIN, the end-of-stream mark of a TCP connection, and the
    /// drain reads the bytes the device sends until it closes the session. The
    /// drain keeps the close from resetting the connection, and a reset can
    /// make a printer discard print data. A printer that keeps the session
    /// open after the FIN makes each print wait the transport's read limit
    /// before it returns.
    ///
    /// What a failed job reached the printer decides whether a retry is safe:
    ///
    /// | Error | What reached the printer | A blind retry |
    /// |---|---|---|
    /// | `Address`, `Connect`, an open timeout | nothing | safe |
    /// | `Write`, a write timeout | part of the job at most | can print a partial receipt and duplicate it |
    /// | `Finish` | the whole job | the device did not end the session cleanly, so the receipt may or may not have printed; a retry can duplicate it |
    ///
    /// # Errors
    ///
    /// Returns [`PrintError::Encode`] when the document cannot be encoded for
    /// the profile, and [`PrintError::Transport`] when the transport cannot
    /// open, write, flush or finish the job. A transport error names the
    /// device address and the step that failed.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # #[cfg(all(feature = "tcp", feature = "builtin-profiles"))]
    /// # {
    /// let profile = slipkit::profile::by_id("TM-T88V")?;
    /// let mut printer = slipkit::Printer::tcp("192.168.1.50", profile)?;
    /// let document = slipkit::Document::from_json(
    ///     r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
    /// )?;
    /// let report = printer.print(&document)?;
    /// # }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn print(&mut self, document: &Document) -> Result<Report, PrintError> {
        let output = self.encode(document)?;
        self.send(&output.bytes)?;
        Ok(output.report)
    }

    /// Sends bytes the caller encoded as one job.
    ///
    /// The bytes are sent unchanged on one connection, with the same job steps
    /// as [`print`](Printer::print): open, write, flush, finish, close.
    /// Options and a painter do not apply, because no document is encoded.
    ///
    /// # Errors
    ///
    /// Returns [`PrintError::Transport`] when the transport cannot open,
    /// write, flush or finish the job. A transport error names the device
    /// address and the step that failed.
    pub fn print_raw(&mut self, bytes: &[u8]) -> Result<(), PrintError> {
        self.send(bytes)
    }

    /// Encodes `document` without opening a connection.
    fn encode(&self, document: &Document) -> Result<Output, PrintError> {
        let encoder = Encoder::new(&self.profile).options(self.options.clone());
        #[cfg(feature = "raster")]
        let encoder = match self.painter {
            Some(painter) => encoder.painter(painter),
            None => encoder,
        };
        Ok(encoder.encode(document)?)
    }

    /// Runs one job and closes the connection after a successful open.
    fn send(&mut self, bytes: &[u8]) -> Result<(), PrintError> {
        self.transport.open()?;
        let result = self
            .transport
            .write_all(bytes)
            .and_then(|()| self.transport.flush())
            .and_then(|()| self.transport.finish());
        self.transport.close();
        result?;
        Ok(())
    }
}
