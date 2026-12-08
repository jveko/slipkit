//! A transport for printers that print on TCP port 9100.
//!
//! A receipt printer with a raw printing port takes the bytes on a connection
//! as the job, with no protocol around them, and one connection carries one
//! job. Port 9100 is that port on the network interfaces Epson and Star
//! printers ship with, so it is the default here.
//!
//! [`TcpTransport`] reads an address once and dials it on every job. The
//! accepted forms are `host`, `host:port`, `[ipv6]`, `[ipv6]:port` and a bare
//! IPv6 address. A form without a port uses 9100. [`Printer::tcp`] builds a
//! printer that prints through this transport.
//!
//! A job ends with a FIN, which closes the write side of the connection, and a
//! drain: the transport reads the bytes the printer sends back until the
//! printer closes the session or the read deadline has passed. One deadline
//! covers the whole drain, so a printer that keeps sending bytes cannot hold
//! the job forever. Draining stops the close from resetting the connection,
//! and a printer can discard print data when a reset arrives.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use slipkit_core::Profile;

use crate::{Operation, Printer, Transport, TransportError};

/// The port a network receipt printer listens on.
const DEFAULT_PORT: u16 = 9100;

/// The connect limit a transport starts with.
const DEFAULT_CONNECT: Duration = Duration::from_secs(10);

/// The write limit a transport starts with.
const DEFAULT_WRITE: Duration = Duration::from_secs(30);

/// The read limit a transport starts with.
const DEFAULT_READ: Duration = Duration::from_secs(5);

/// A connection to a printer on TCP port 9100.
///
/// The transport reads an address, opens one connection per job, and closes it
/// after the job. [`open`](Transport::open) sets `TCP_NODELAY`, which stops
/// the operating system from waiting to combine small sends, and the write and
/// read limits.
///
/// The timeouts are 10 s for connecting, 30 s for writing and 5 s for reading.
/// A zero duration removes that limit, and the operating system limit then
/// applies.
///
/// A job ends with a FIN, which closes the write side of the connection, and a
/// drain: the transport reads the bytes the printer sends back until the
/// printer closes the session or the read limit has passed. A printer that
/// keeps the session open makes a print wait that time. Closing with unread
/// bytes would make the operating system send a reset, and a printer can
/// discard print data when a reset arrives, so the drain reads them first.
#[derive(Debug)]
pub struct TcpTransport {
    address: Address,
    timeouts: Timeouts,
    stream: Option<TcpStream>,
}

/// The limits a job runs under. [`None`] means no limit is set.
#[derive(Debug, Clone, Copy)]
struct Timeouts {
    connect: Option<Duration>,
    write: Option<Duration>,
    read: Option<Duration>,
}

/// A printer address in canonical form.
#[derive(Debug, Clone)]
struct Address {
    /// The address as the caller sees it, with its port and IPv6 brackets.
    text: String,
    /// The host to resolve: an IP literal or a name.
    host: String,
    port: u16,
}

impl TcpTransport {
    /// Reads `address` for a printer on TCP port 9100.
    ///
    /// The accepted forms are `host`, `host:port`, `[ipv6]`, `[ipv6]:port` and
    /// a bare IPv6 address, and a form without a port uses 9100. An IPv6
    /// address with a port needs brackets, because an unbracketed address with
    /// a numeric tail reads as one IPv6 address on the default port.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::Address`] when the address cannot be read: an
    /// empty host, port 0, a port that is not digits, a host made of digits
    /// and dots that is not four decimal parts, an IPv6 scope id, a closing
    /// bracket with text after it, a host with whitespace or control
    /// characters, or a host that is not ASCII.
    ///
    /// # Examples
    ///
    /// ```
    /// let transport = slipkit::TcpTransport::new("192.168.1.50")?;
    /// assert_eq!(transport.address(), "192.168.1.50:9100");
    /// # Ok::<(), slipkit::TransportError>(())
    /// ```
    pub fn new(address: &str) -> Result<Self, TransportError> {
        Ok(Self {
            address: Address::parse(address)?,
            timeouts: Timeouts {
                connect: Some(DEFAULT_CONNECT),
                write: Some(DEFAULT_WRITE),
                read: Some(DEFAULT_READ),
            },
            stream: None,
        })
    }

    /// The printer address in canonical form.
    ///
    /// The form fills in the default port and puts an IPv6 address in
    /// brackets, so it names exactly the host and port a job dials.
    pub fn address(&self) -> &str {
        &self.address.text
    }

    /// Sets the limit for opening a connection. Default 10 s.
    ///
    /// The limit covers every address a host name resolves to, so a slow
    /// address cannot make the open wait longer than the limit. A zero
    /// duration removes the limit.
    #[must_use]
    pub fn connect_timeout(mut self, timeout: Duration) -> Self {
        self.timeouts.connect = Some(timeout).filter(|timeout| !timeout.is_zero());
        self
    }

    /// Sets how long the printer may stop reading during a write. Default 30 s.
    ///
    /// The limit applies to each send, not to the whole job, so a printer that
    /// reads slowly keeps the job going. A printer that stops reading fills
    /// the buffers of the connection, and the job fails when this limit passes
    /// instead of blocking. A zero duration removes the limit.
    #[must_use]
    pub fn write_timeout(mut self, timeout: Duration) -> Self {
        self.timeouts.write = Some(timeout).filter(|timeout| !timeout.is_zero());
        self
    }

    /// Sets the limit for reading from the printer. Default 5 s.
    ///
    /// This limit covers the drain that ends a job, so a printer that keeps
    /// the session open after the FIN makes each print wait it. It is one
    /// deadline for the whole drain, not a limit per read, so a printer that
    /// keeps sending bytes cannot hold the print forever. When the deadline
    /// passes, the job ends and the connection closes.
    ///
    /// A shorter limit returns sooner, but it can close the connection before
    /// the printer has sent its status bytes. Closing with unread bytes sends
    /// a reset, and a printer can discard print data when a reset arrives. A
    /// zero duration removes the limit and waits for the printer to close the
    /// session.
    #[must_use]
    pub fn read_timeout(mut self, timeout: Duration) -> Self {
        self.timeouts.read = Some(timeout).filter(|timeout| !timeout.is_zero());
        self
    }
}

impl Transport for TcpTransport {
    fn open(&mut self) -> Result<(), TransportError> {
        let address = &self.address.text;
        let timeouts = self.timeouts;
        let resolved: Vec<SocketAddr> = (self.address.host.as_str(), self.address.port)
            .to_socket_addrs()
            .map_err(|source| classify(address, timeouts, Operation::Open, source))?
            .collect();
        let stream = connect_any(&resolved, timeouts.connect, |addr, limit| match limit {
            Some(limit) => TcpStream::connect_timeout(addr, limit),
            None => TcpStream::connect(addr),
        })
        .map_err(|failure| match failure {
            ConnectFailure::TimedOut => TransportError::Timeout {
                address: address.to_owned(),
                operation: Operation::Open,
                after: timeouts.connect,
            },
            ConnectFailure::Failed(source) => classify(address, timeouts, Operation::Open, source),
        })?;
        stream
            .set_write_timeout(timeouts.write)
            .map_err(|source| classify(address, timeouts, Operation::Open, source))?;
        stream
            .set_read_timeout(timeouts.read)
            .map_err(|source| classify(address, timeouts, Operation::Open, source))?;
        stream
            .set_nodelay(true)
            .map_err(|source| classify(address, timeouts, Operation::Open, source))?;
        self.stream = Some(stream);
        Ok(())
    }

    fn write_all(&mut self, bytes: &[u8]) -> Result<(), TransportError> {
        let address = &self.address.text;
        let timeouts = self.timeouts;
        let stream = self.stream.as_mut().ok_or_else(|| TransportError::Write {
            address: address.to_owned(),
            source: not_connected(),
        })?;
        stream
            .write_all(bytes)
            .map_err(|source| classify(address, timeouts, Operation::Write, source))
    }

    fn flush(&mut self) -> Result<(), TransportError> {
        let address = &self.address.text;
        let timeouts = self.timeouts;
        let stream = self.stream.as_mut().ok_or_else(|| TransportError::Write {
            address: address.to_owned(),
            source: not_connected(),
        })?;
        stream
            .flush()
            .map_err(|source| classify(address, timeouts, Operation::Write, source))
    }

    fn read(&mut self, buf: &mut [u8]) -> Result<usize, TransportError> {
        let address = &self.address.text;
        let timeouts = self.timeouts;
        let stream = self.stream.as_mut().ok_or_else(|| TransportError::Read {
            address: address.to_owned(),
            source: not_connected(),
        })?;
        stream
            .read(buf)
            .map_err(|source| classify(address, timeouts, Operation::Read, source))
    }

    fn finish(&mut self) -> Result<(), TransportError> {
        let address = &self.address.text;
        let timeouts = self.timeouts;
        let Some(stream) = self.stream.as_mut() else {
            return Ok(());
        };
        stream.flush().map_err(|source| TransportError::Finish {
            address: address.to_owned(),
            source,
        })?;
        stream
            .shutdown(Shutdown::Write)
            .map_err(|source| TransportError::Finish {
                address: address.to_owned(),
                source,
            })?;
        drain(stream, timeouts.read).map_err(|source| TransportError::Finish {
            address: address.to_owned(),
            source,
        })?;
        stream
            .set_read_timeout(timeouts.read)
            .map_err(|source| TransportError::Finish {
                address: address.to_owned(),
                source,
            })
    }

    fn close(&mut self) {
        self.stream = None;
    }
}

impl<'a> Printer<'a, TcpTransport> {
    /// A printer at `address` on TCP port 9100.
    ///
    /// The address is read when the printer is created and resolved when a job
    /// is printed. [`TcpTransport::new`] lists the accepted forms.
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::Address`] when the address cannot be read.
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
    pub fn tcp(address: &str, profile: Profile) -> Result<Self, TransportError> {
        Ok(Self::new(profile, TcpTransport::new(address)?))
    }
}

impl Address {
    /// Reads an address, or says why it cannot be read.
    fn parse(input: &str) -> Result<Self, TransportError> {
        let address_error = |reason: &str| TransportError::Address {
            address: input.to_owned(),
            reason: reason.to_owned(),
        };
        if input.contains('%') {
            return Err(address_error(
                "an IPv6 scope id is not supported; use a global address or a name",
            ));
        }
        if let Ok(ip) = input.parse::<IpAddr>() {
            return Ok(Self::new(ip.to_string(), DEFAULT_PORT));
        }
        if let Some(rest) = input.strip_prefix('[') {
            let (inside, after) = rest
                .split_once(']')
                .ok_or_else(|| address_error("the address has no closing bracket"))?;
            let ip: IpAddr = inside
                .parse()
                .map_err(|_| address_error("the brackets do not hold an IP address"))?;
            let port = match after.strip_prefix(':') {
                Some(port) => parse_port(port).map_err(|reason| address_error(&reason))?,
                None if after.is_empty() => DEFAULT_PORT,
                None => {
                    return Err(address_error("only a port may follow the closing bracket"));
                }
            };
            return Ok(Self::new(ip.to_string(), port));
        }
        if let Some((host, port)) = input.rsplit_once(':') {
            if host.contains(':') {
                return Err(address_error(
                    "a port needs one colon; write an IPv6 address with brackets",
                ));
            }
            check_host(host).map_err(|reason| address_error(&reason))?;
            let port = parse_port(port).map_err(|reason| address_error(&reason))?;
            return Ok(Self::new(host.to_owned(), port));
        }
        check_host(input).map_err(|reason| address_error(&reason))?;
        Ok(Self::new(input.to_owned(), DEFAULT_PORT))
    }

    /// Builds the canonical text for a host and a port.
    fn new(host: String, port: u16) -> Self {
        let text = if host.contains(':') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        Self { text, host, port }
    }
}

/// Checks a host before it is resolved or shown.
fn check_host(host: &str) -> Result<(), String> {
    if host.is_empty() {
        return Err(String::from("the address has no host"));
    }
    if let Some(ch) = host
        .chars()
        .find(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(format!("the host contains {ch:?}"));
    }
    if !host.is_ascii() {
        return Err(String::from(
            "the host is not ASCII; use the ASCII (punycode) form of the name",
        ));
    }
    if looks_like_ipv4(host) && host.parse::<Ipv4Addr>().is_err() {
        return Err(String::from(
            "the host looks like an IPv4 address but is not four decimal parts",
        ));
    }
    Ok(())
}

/// Whether `host` is made only of digits, dots and `0x` parts.
///
/// The resolver reads such a host as a shorthand address, so a host that
/// matches this shape must parse as a four-part IPv4 address to be used.
fn looks_like_ipv4(host: &str) -> bool {
    !host.is_empty()
        && host.split('.').all(|part| {
            part.bytes().all(|byte| byte.is_ascii_digit())
                || part
                    .get(..2)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case("0x"))
                    && part[2..].bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

/// Reads a port that is made of digits only.
fn parse_port(text: &str) -> Result<u16, String> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("`{}` is not a port", text.escape_debug()));
    }
    let port: u16 = text
        .parse()
        .map_err(|_| format!("`{}` is not a port", text.escape_debug()))?;
    if port == 0 {
        return Err(String::from("port 0 is not a printer port"));
    }
    Ok(port)
}

/// The error for a step that needs an open connection.
fn not_connected() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "the transport is not open")
}

/// Why a list of addresses did not connect.
enum ConnectFailure {
    /// The last address failed with this error.
    Failed(io::Error),
    /// The budget ran out.
    TimedOut,
}

/// Connects to the first address that accepts, within one budget.
///
/// Each address gets the time that is left of the budget, so a slow address
/// cannot make the whole open wait longer than the limit. A timeout ends the
/// search, and any other error moves to the next address.
fn connect_any<T, C>(
    addrs: &[SocketAddr],
    budget: Option<Duration>,
    connect: C,
) -> Result<T, ConnectFailure>
where
    C: FnMut(&SocketAddr, Option<Duration>) -> io::Result<T>,
{
    connect_any_with(addrs, budget, connect, Instant::now)
}

/// Connects within one budget, reading the clock from `now`.
fn connect_any_with<T, C, N>(
    addrs: &[SocketAddr],
    budget: Option<Duration>,
    mut connect: C,
    mut now: N,
) -> Result<T, ConnectFailure>
where
    C: FnMut(&SocketAddr, Option<Duration>) -> io::Result<T>,
    N: FnMut() -> Instant,
{
    let deadline = budget.map(|budget| now() + budget);
    let mut last = None;
    for addr in addrs {
        let remaining = match deadline {
            Some(deadline) => {
                let remaining = deadline.saturating_duration_since(now());
                if remaining.is_zero() {
                    return Err(ConnectFailure::TimedOut);
                }
                Some(remaining)
            }
            None => None,
        };
        match connect(addr, remaining) {
            Ok(value) => return Ok(value),
            Err(source) if is_timeout(&source) => return Err(ConnectFailure::TimedOut),
            Err(source) => last = Some(source),
        }
    }
    Err(ConnectFailure::Failed(last.unwrap_or_else(|| {
        io::Error::other("the address resolved to no address")
    })))
}

/// Classifies a socket error for an operation that reports timeouts.
fn classify(
    address: &str,
    timeouts: Timeouts,
    operation: Operation,
    source: io::Error,
) -> TransportError {
    if is_timeout(&source) {
        let after = match operation {
            Operation::Open => timeouts.connect,
            Operation::Write => timeouts.write,
            Operation::Read => timeouts.read,
        };
        return TransportError::Timeout {
            address: address.to_owned(),
            operation,
            after,
        };
    }
    let address = address.to_owned();
    match operation {
        Operation::Open => TransportError::Connect { address, source },
        Operation::Write => TransportError::Write { address, source },
        Operation::Read => TransportError::Read { address, source },
    }
}

/// Whether an error reports that the operation ran out of time.
fn is_timeout(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// A reader whose reads can be limited to the time left.
trait DrainReader: Read {
    /// Limits the next reads to `remaining`.
    fn set_read_deadline(&mut self, remaining: Duration) -> io::Result<()>;
}

impl DrainReader for TcpStream {
    fn set_read_deadline(&mut self, remaining: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(remaining))
    }
}

/// Reads and discards the bytes the printer sends after the FIN.
///
/// The limit is one deadline for the whole drain. Each read gets the time that
/// is left, so a printer that keeps sending bytes cannot hold the job forever.
/// A read timeout ends the drain with success. Any other read error is
/// returned, because the printer did not end the session cleanly.
fn drain<R: DrainReader>(reader: &mut R, limit: Option<Duration>) -> io::Result<()> {
    drain_with(reader, limit, Instant::now)
}

/// Reads and discards the bytes the printer sends after the FIN, reading the
/// clock from `now`.
fn drain_with<R, N>(reader: &mut R, limit: Option<Duration>, mut now: N) -> io::Result<()>
where
    R: DrainReader,
    N: FnMut() -> Instant,
{
    let deadline = limit.map(|limit| now() + limit);
    let mut buf = [0u8; 1024];
    loop {
        if let Some(deadline) = deadline {
            let remaining = deadline.saturating_duration_since(now());
            if remaining.is_zero() {
                return Ok(());
            }
            reader.set_read_deadline(remaining)?;
        }
        match reader.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) if is_timeout(&error) => return Ok(()),
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::io::{self, Write};
    use std::net::{SocketAddr, TcpListener};
    use std::time::{Duration, Instant};

    use super::{
        ConnectFailure, DEFAULT_PORT, DrainReader, TcpTransport, Timeouts, classify, connect_any,
        connect_any_with, drain, drain_with,
    };
    use crate::{Operation, Transport, TransportError};

    fn addr(port: u16) -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], port))
    }

    fn timeouts() -> Timeouts {
        Timeouts {
            connect: Some(Duration::from_secs(10)),
            write: Some(Duration::from_secs(30)),
            read: Some(Duration::from_secs(5)),
        }
    }

    fn listener() -> (TcpListener, String) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        (listener, address)
    }

    #[test]
    fn an_ipv4_shaped_host_must_be_four_decimal_parts() {
        for input in [
            "1.2.3",
            "127.1",
            "0x7f.1",
            "1.2.3.4.5",
            "999.1.1.1",
            "123",
            "0177.0.0.1",
        ] {
            assert!(
                matches!(
                    TcpTransport::new(input),
                    Err(TransportError::Address { .. })
                ),
                "{input} must be rejected"
            );
        }
        assert!(TcpTransport::new("1.2.3.4").is_ok());
    }

    #[test]
    fn an_ipv6_scope_id_is_rejected_with_a_reason() {
        for input in ["[fe80::1%2]", "[fe80::1%2]:9100", "fe80::1%2"] {
            match TcpTransport::new(input) {
                Err(TransportError::Address { reason, .. }) => {
                    assert!(reason.contains("scope id"), "{reason}");
                }
                other => panic!("{input} must be rejected, got {other:?}"),
            }
        }
    }

    #[test]
    fn a_short_or_prefixed_name_is_not_an_ipv4_shape() {
        for name in ["a", "ab", "0xg"] {
            assert!(!super::looks_like_ipv4(name), "{name} is a name");
            assert!(TcpTransport::new(name).is_ok(), "{name} is a name");
        }
        assert!(super::looks_like_ipv4("123"));
        assert!(matches!(
            TcpTransport::new("123"),
            Err(TransportError::Address { .. })
        ));
        assert!(super::looks_like_ipv4("0X1"));
        assert!(matches!(
            TcpTransport::new("0X1"),
            Err(TransportError::Address { .. })
        ));
    }

    #[test]
    fn an_empty_host_is_not_an_ipv4_shape() {
        assert!(!super::looks_like_ipv4(""));
        assert!(super::looks_like_ipv4("1.2.3"));
    }

    #[test]
    fn a_port_must_be_digits_and_not_zero() {
        for input in ["host:+9100", "host:-1", "host: 9100", "host:0", "host:"] {
            assert!(
                matches!(
                    TcpTransport::new(input),
                    Err(TransportError::Address { .. })
                ),
                "{input} must be rejected"
            );
        }
    }

    #[test]
    fn a_control_character_in_the_port_is_escaped() {
        for input in ["printer.local:\u{1b}", "[2001:db8::1]:\u{7}"] {
            let error = TcpTransport::new(input).unwrap_err();
            assert!(matches!(error, TransportError::Address { .. }));
            let message = error.to_string();
            assert!(message.contains("\\u{"), "{message:?}");
            assert!(
                !message.chars().any(char::is_control),
                "the message carries a control character: {message:?}"
            );
        }
    }

    #[test]
    fn a_control_character_in_the_host_is_rejected_and_escaped() {
        let error = TcpTransport::new("ho\u{7}st").unwrap_err();
        assert!(matches!(error, TransportError::Address { .. }));
        let message = error.to_string();
        assert!(message.contains("\\u{7}"), "{message}");
        assert!(!message.contains('\u{7}'), "{message}");
    }

    #[test]
    fn a_non_ascii_host_is_rejected_with_a_reason() {
        for input in ["ho\u{202e}st", "ho\u{200b}st"] {
            match TcpTransport::new(input) {
                Err(TransportError::Address { reason, .. }) => assert_eq!(
                    reason,
                    "the host is not ASCII; use the ASCII (punycode) form of the name"
                ),
                other => panic!("{input:?} must be rejected, got {other:?}"),
            }
        }
    }

    #[test]
    fn finish_restores_the_read_timeout() {
        let (listener, address) = listener();
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let peer = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for _ in 0..30 {
                if stream.write_all(&[0x12]).is_err() {
                    break;
                }
                if stopped.recv_timeout(Duration::from_millis(50)).is_ok() {
                    break;
                }
            }
        });
        let mut transport = TcpTransport::new(&address)
            .unwrap()
            .read_timeout(Duration::from_millis(222));
        transport.open().unwrap();
        transport.write_all(b"job").unwrap();
        transport.finish().unwrap();
        let stream = transport.stream.as_ref().unwrap();
        assert_eq!(
            stream.read_timeout().unwrap(),
            Some(Duration::from_millis(222)),
            "a read after the job uses the configured limit"
        );
        transport.close();
        stop.send(()).unwrap();
        peer.join().unwrap();
    }

    #[test]
    fn a_transport_has_the_default_timeouts() {
        let transport = TcpTransport::new("192.168.1.50").unwrap();
        assert_eq!(transport.timeouts.connect, Some(Duration::from_secs(10)));
        assert_eq!(transport.timeouts.write, Some(Duration::from_secs(30)));
        assert_eq!(transport.timeouts.read, Some(Duration::from_secs(5)));
        assert_eq!(transport.address.port, DEFAULT_PORT);
        assert_eq!(transport.address.text, "192.168.1.50:9100");
    }

    #[test]
    fn a_zero_timeout_removes_the_limit() {
        let transport = TcpTransport::new("192.168.1.50")
            .unwrap()
            .connect_timeout(Duration::ZERO)
            .write_timeout(Duration::ZERO)
            .read_timeout(Duration::ZERO);
        assert_eq!(transport.timeouts.connect, None);
        assert_eq!(transport.timeouts.write, None);
        assert_eq!(transport.timeouts.read, None);
    }

    #[test]
    fn open_sets_the_socket_options() {
        let (_listener, address) = listener();
        let mut transport = TcpTransport::new(&address)
            .unwrap()
            .write_timeout(Duration::from_millis(111))
            .read_timeout(Duration::from_millis(222));
        transport.open().unwrap();
        let stream = transport.stream.as_ref().unwrap();
        assert!(stream.nodelay().unwrap());
        assert_eq!(
            stream.write_timeout().unwrap(),
            Some(Duration::from_millis(111))
        );
        assert_eq!(
            stream.read_timeout().unwrap(),
            Some(Duration::from_millis(222))
        );
    }

    #[test]
    fn open_leaves_a_disabled_timeout_unset() {
        let (_listener, address) = listener();
        let mut transport = TcpTransport::new(&address)
            .unwrap()
            .write_timeout(Duration::ZERO)
            .read_timeout(Duration::ZERO);
        transport.open().unwrap();
        let stream = transport.stream.as_ref().unwrap();
        assert_eq!(stream.write_timeout().unwrap(), None);
        assert_eq!(stream.read_timeout().unwrap(), None);
    }

    #[test]
    fn printer_tcp_reads_the_address() {
        let profile =
            slipkit_core::profile::generic(576, slipkit_core::profile::Protocol::EscPos).unwrap();
        match crate::Printer::tcp("host:+9100", profile) {
            Err(TransportError::Address { address, .. }) => assert_eq!(address, "host:+9100"),
            other => panic!("expected an address error, got {other:?}"),
        }
    }

    #[test]
    fn a_step_before_open_is_not_connected() {
        let mut transport = TcpTransport::new("192.168.1.50:9100").unwrap();
        match transport.write_all(b"job") {
            Err(TransportError::Write { address, .. }) => assert_eq!(address, transport.address()),
            other => panic!("expected a write error, got {other:?}"),
        }
        match transport.flush() {
            Err(TransportError::Write { address, source }) => {
                assert_eq!(address, transport.address());
                assert_eq!(source.kind(), io::ErrorKind::NotConnected);
            }
            other => panic!("expected a write error, got {other:?}"),
        }
        let mut buf = [0u8; 1];
        match transport.read(&mut buf) {
            Err(TransportError::Read { address, source }) => {
                assert_eq!(address, transport.address());
                assert_eq!(source.kind(), io::ErrorKind::NotConnected);
            }
            other => panic!("expected a read error, got {other:?}"),
        }
    }

    #[test]
    fn finishing_without_open_succeeds() {
        let mut transport = TcpTransport::new("192.168.1.50:9100").unwrap();
        transport.finish().unwrap();
    }

    #[test]
    fn close_releases_the_connection() {
        let (_listener, address) = listener();
        let mut transport = TcpTransport::new(&address).unwrap();
        transport.open().unwrap();
        transport.close();
        match transport.write_all(b"job") {
            Err(TransportError::Write { address: named, .. }) => assert_eq!(named, address),
            other => panic!("expected a write error, got {other:?}"),
        }
    }

    #[test]
    fn connecting_falls_through_a_refused_address() {
        let calls = std::cell::Cell::new(0);
        let result = connect_any(
            &[addr(1), addr(2)],
            Some(Duration::from_secs(1)),
            |addr, _| {
                calls.set(calls.get() + 1);
                if addr.port() == 1 {
                    Err(io::Error::from(io::ErrorKind::ConnectionRefused))
                } else {
                    Ok(addr.port())
                }
            },
        );
        assert!(matches!(result, Ok(2)));
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn each_address_gets_what_is_left_of_the_budget() {
        let seen = std::cell::RefCell::new(Vec::new());
        let start = Instant::now();
        let ticks = std::cell::Cell::new(0u32);
        let mut now = || {
            let tick = ticks.get();
            ticks.set(tick + 1);
            start + Duration::from_millis(20) * tick
        };
        let result: Result<u16, ConnectFailure> = connect_any_with(
            &[addr(1), addr(2)],
            Some(Duration::from_millis(500)),
            |_, limit| {
                seen.borrow_mut().push(limit);
                Err(io::Error::from(io::ErrorKind::ConnectionRefused))
            },
            &mut now,
        );
        assert!(matches!(result, Err(ConnectFailure::Failed(_))));
        let seen = seen.borrow();
        assert_eq!(
            *seen,
            [
                Some(Duration::from_millis(480)),
                Some(Duration::from_millis(460))
            ],
            "each address gets the time left of the budget"
        );
    }

    #[test]
    fn a_spent_budget_times_out_without_connecting() {
        let calls = std::cell::Cell::new(0);
        let result = connect_any(&[addr(1)], Some(Duration::ZERO), |_, _| {
            calls.set(calls.get() + 1);
            Ok(())
        });
        assert!(matches!(result, Err(ConnectFailure::TimedOut)));
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn a_disabled_budget_passes_no_limit() {
        let limits = std::cell::RefCell::new(Vec::new());
        let result = connect_any(&[addr(1)], None, |_, limit| {
            limits.borrow_mut().push(limit);
            Ok(1)
        });
        assert!(matches!(result, Ok(1)));
        assert_eq!(*limits.borrow(), vec![None]);
    }

    #[test]
    fn a_connect_timeout_stops_the_search() {
        let calls = std::cell::Cell::new(0);
        let result: Result<u16, ConnectFailure> =
            connect_any(&[addr(1), addr(2)], Some(Duration::from_secs(1)), |_, _| {
                calls.set(calls.get() + 1);
                Err(io::Error::from(io::ErrorKind::WouldBlock))
            });
        assert!(matches!(result, Err(ConnectFailure::TimedOut)));
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn an_empty_address_list_fails_without_connecting() {
        let calls = std::cell::Cell::new(0);
        let result: Result<u16, ConnectFailure> =
            connect_any(&[], Some(Duration::from_secs(1)), |_, _| {
                calls.set(calls.get() + 1);
                Ok(0)
            });
        assert!(matches!(result, Err(ConnectFailure::Failed(_))));
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn a_timeout_is_classified_with_the_operation_limit() {
        for (operation, after) in [
            (Operation::Open, Duration::from_secs(10)),
            (Operation::Write, Duration::from_secs(30)),
            (Operation::Read, Duration::from_secs(5)),
        ] {
            for kind in [io::ErrorKind::WouldBlock, io::ErrorKind::TimedOut] {
                match classify(
                    "192.168.1.50:9100",
                    timeouts(),
                    operation,
                    io::Error::from(kind),
                ) {
                    TransportError::Timeout {
                        address,
                        operation: named,
                        after: Some(limit),
                    } => {
                        assert_eq!(address, "192.168.1.50:9100");
                        assert_eq!(named, operation);
                        assert_eq!(limit, after);
                    }
                    other => panic!("{kind:?} must be a timeout, got {other:?}"),
                }
            }
        }
    }

    #[test]
    fn a_timeout_without_a_limit_carries_none() {
        let timeouts = Timeouts {
            connect: None,
            write: None,
            read: None,
        };
        match classify(
            "192.168.1.50:9100",
            timeouts,
            Operation::Write,
            io::Error::from(io::ErrorKind::WouldBlock),
        ) {
            TransportError::Timeout { after: None, .. } => {}
            other => panic!("expected a timeout without a limit, got {other:?}"),
        }
    }

    #[test]
    fn an_io_error_is_classified_by_operation() {
        let refused = classify(
            "192.168.1.50:9100",
            timeouts(),
            Operation::Open,
            io::Error::from(io::ErrorKind::ConnectionRefused),
        );
        assert!(matches!(refused, TransportError::Connect { .. }));
        let reset = classify(
            "192.168.1.50:9100",
            timeouts(),
            Operation::Read,
            io::Error::from(io::ErrorKind::ConnectionReset),
        );
        assert!(matches!(reset, TransportError::Read { .. }));
        let broken = classify(
            "192.168.1.50:9100",
            timeouts(),
            Operation::Write,
            io::Error::from(io::ErrorKind::BrokenPipe),
        );
        assert!(matches!(broken, TransportError::Write { .. }));
    }

    #[test]
    fn drain_returns_ok_on_a_read_timeout() {
        let mut reader = Fake::new(vec![Step::Fail(io::ErrorKind::WouldBlock)]);
        drain(&mut reader, Some(Duration::from_millis(200))).unwrap();
        assert_eq!(reader.reads, 1);
    }

    #[test]
    fn drain_reports_a_reset() {
        let mut reader = Fake::new(vec![Step::Fail(io::ErrorKind::ConnectionReset)]);
        let error = drain(&mut reader, Some(Duration::from_millis(200))).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
    }

    #[test]
    fn drain_reads_until_the_stream_ends() {
        let mut reader = Fake::new(vec![Step::Data(3), Step::Data(4), Step::Data(0)]);
        drain(&mut reader, Some(Duration::from_secs(1))).unwrap();
        assert_eq!(reader.reads, 3);
    }

    #[test]
    fn drain_retries_an_interrupted_read() {
        let mut reader = Fake::new(vec![Step::Fail(io::ErrorKind::Interrupted), Step::Data(0)]);
        drain(&mut reader, Some(Duration::from_secs(1))).unwrap();
        assert_eq!(reader.reads, 2);
    }

    #[test]
    fn drain_stops_when_the_deadline_has_passed() {
        let mut reader = Fake::new(Vec::new());
        drain(&mut reader, Some(Duration::ZERO)).unwrap();
        assert_eq!(reader.reads, 0);
    }

    #[test]
    fn drain_without_a_limit_sets_no_deadline() {
        let mut reader = Fake::new(vec![Step::Data(2), Step::Data(0)]);
        drain(&mut reader, None).unwrap();
        assert!(reader.deadlines.is_empty());
    }

    #[test]
    fn drain_gives_each_read_the_time_left() {
        let start = Instant::now();
        let ticks = std::cell::Cell::new(0u32);
        let mut now = || {
            let tick = ticks.get();
            ticks.set(tick + 1);
            start + Duration::from_millis(100) * tick
        };
        let mut reader = Fake::new(vec![Step::Data(1), Step::Data(1), Step::Data(0)]);
        drain_with(&mut reader, Some(Duration::from_secs(1)), &mut now).unwrap();
        assert_eq!(reader.reads, 3);
        assert_eq!(
            reader.deadlines,
            [
                Duration::from_millis(900),
                Duration::from_millis(800),
                Duration::from_millis(700)
            ],
            "each read gets the time left of one deadline"
        );
        assert!(reader.deadlines[1] < reader.deadlines[0]);
    }

    #[test]
    fn drain_reports_a_deadline_it_cannot_set() {
        let mut reader = Fake::new(Vec::new()).with_deadline_error(io::ErrorKind::InvalidInput);
        let error = drain(&mut reader, Some(Duration::from_secs(1))).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(reader.reads, 0);
    }

    /// One scripted result of a read.
    #[derive(Clone, Copy)]
    enum Step {
        Data(usize),
        Fail(io::ErrorKind),
    }

    /// A reader that returns scripted results and records how it was driven.
    struct Fake {
        results: VecDeque<Step>,
        reads: usize,
        deadlines: Vec<Duration>,
        deadline_error: Option<io::ErrorKind>,
    }

    impl Fake {
        fn new(results: Vec<Step>) -> Self {
            Self {
                results: results.into(),
                reads: 0,
                deadlines: Vec::new(),
                deadline_error: None,
            }
        }

        fn with_deadline_error(mut self, kind: io::ErrorKind) -> Self {
            self.deadline_error = Some(kind);
            self
        }
    }

    impl io::Read for Fake {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            self.reads += 1;
            match self.results.pop_front() {
                Some(Step::Data(read)) => Ok(read),
                Some(Step::Fail(kind)) => Err(io::Error::from(kind)),
                None => panic!("the drain read past its script"),
            }
        }
    }

    impl DrainReader for Fake {
        fn set_read_deadline(&mut self, remaining: Duration) -> io::Result<()> {
            self.deadlines.push(remaining);
            match self.deadline_error {
                Some(kind) => Err(io::Error::from(kind)),
                None => Ok(()),
            }
        }
    }
}
